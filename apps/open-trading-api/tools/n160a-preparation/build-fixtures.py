#!/usr/bin/env python3
"""Synthetic offline golden authoring. Expected verdicts are stated here from
N16 §4, not obtained from any decoder. No market or broker facts are asserted.
Run explicitly to regenerate; the test runner only reads committed goldens.
"""
import copy
import hashlib
import json
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2] / 'contracts'
OUT = ROOT / 'fixtures/intraday-evidence-v1'
OUT.mkdir(parents=True, exist_ok=True)
def clone(x): return copy.deepcopy(x)
def compact(x): return json.dumps(x, ensure_ascii=False, separators=(',', ':'))
def digest(x): return hashlib.sha256(x.encode()).hexdigest()
def epoch(x): return int(datetime.fromisoformat(x).timestamp())
T = epoch('2026-09-09T13:30:00+00:00')
IDENTITY = dict(provider='synthetic', market='US', listing_exchange='NAS', symbol='TEST', venue='us', price_basis='synthetic_raw', source_period='1m', label_version='interval_start.v1', trading_date='2026-09-09', from_ts=T, to_ts=T+60)
GEN = dict(response='synthetic:response:1',calendar='synthetic:calendar:1',slot_contract='synthetic:slot:1',source='synthetic:source:1',evidence=None,policy='synthetic:policy:1')
def slot_id(identity, slot, generation):
    fields=['intraday-slot.v1']+[identity[k] for k in ('provider','market','listing_exchange','symbol','venue','price_basis','source_period','label_version','trading_date')]+[str(slot['ts']),str(slot['ts_end']),generation['slot_contract'],generation['source']]
    return digest(''.join('N;' if x is None else f'S{len(x.encode())}:{x};' for x in fields))
BASE=dict(schema_version=1,capabilities=[],status='unavailable',reason='evidence_not_available',identity=IDENTITY,as_of_ts=T+120,data_as_of_ts=None,fetched_at_ts=None,fresh_until_ts=None,retry_after_ts=None,generation=GEN,observation=None,fetch=dict(state='not_attempted',stop_reason='not_requested',page_chain_hash=None),slots=[],proofs=[],coverage=dict(window_complete=False,verified_prefix_end_ts=None),truncated=False,next_from_ts=None)
def context(e): return dict(identity=clone(e['identity']), generation=clone(e['generation']),rows=[],authorities=[],required_capabilities=[])
def slot(e, state='unverified', start=T, end=T+60):
    x=dict(ts=start,ts_end=end,settled_at=end,kind='continuous',state=state,row_ts=None,reason=None,proof_ids=[],finality='unknown')
    x['slot_id']=slot_id(e['identity'],x,e['generation']);return x
def positive(no_trade=False):
    e=clone(BASE); c=context(e)
    e.update(status='available',reason=None,capabilities=['slot_states.v1','no_trade_proof.v1' if no_trade else 'provider_rows.v1'])
    row=dict(ts=T,o=100,h=102,l=99,c=101,v=3)
    payload=compact({'synthetic_only':True,'rows':[] if no_trade else [clone(row)]})
    contract='SYNTHETIC ONLY: exhaustive exact-window fixture authority v1\n'
    p=dict(id='synthetic-proof-1',kind='verified_no_trade' if no_trade else 'provider_row',from_ts=T,to_ts=T+60,source_generation=GEN['source'],payload_sha256=digest(payload),contract_sha256=digest(contract),source_id='synthetic-contract.v1',price_basis=IDENTITY['price_basis'],expires_at_ts=None)
    a={**clone(p),'identity':clone(e['identity']),'payload_utf8':payload,'contract_utf8':contract,'window_verified':True,'rows':[] if no_trade else [clone(row)]}
    x=slot(e,'verified_no_trade' if no_trade else 'verified_trade');x.update(row_ts=None if no_trade else T,proof_ids=[p['id']],finality='final')
    e.update(slots=[x],proofs=[p],coverage=dict(window_complete=True,verified_prefix_end_ts=T+60));c.update(rows=[] if no_trade else [row],authorities=[a],atomic_slots=[clone(x)]);return e,c
CASES=[]
def add(name,e,c=None,status='unavailable',reason='evidence_not_available',states=None,complete=False,prefix=None,valid=True,requirement='§4 strict wire',raw=None):
    entry=dict(id=name,requirement=requirement,provenance='synthetic; no broker/API/capture assertion',expect=dict(status=status,reason=reason,window_complete=complete,verified_prefix_end_ts=prefix),schema_valid=valid)
    if states is not None: entry['expect']['slots']=[dict(slot_id=x['slot_id'],state=state) for x,state in zip(e['slots'],states)]
    if raw is None and e is not None: raw=compact(e)
    if raw is not None:
        file=name+'.json';(OUT/file).write_text(raw,encoding='utf8');entry.update(wire=file,sha256=digest(raw),bytes=len(raw.encode()))
    else: entry['wire']=None
    entry['context']=context(e) if c is None and isinstance(e,dict) and 'identity'in e else c
    CASES.append(entry)
add('unknown-valid',clone(BASE),states=[])
add('old-absent',None,reason='old_server_or_not_supported',valid=None)
for name,raw in [('literal-null','null'),('empty-object','{}'),('array','[]'),('malformed','{')]:add(name,None,reason='invalid_evidence',valid=False,raw=raw)
# Every required field is independently removed, including nested nullable fields.
schema=json.loads((ROOT/'intraday-evidence-v1.schema.json').read_text())
for section,obj in [('root',BASE),('identity',IDENTITY),('generation',GEN),('fetch',BASE['fetch']),('coverage',BASE['coverage'])]:
    for k in obj:
        e=clone(BASE);del (e if section=='root' else e[section])[k]
        add('missing-'+section+'-'+k,e,c=context(BASE),reason='invalid_evidence',valid=False)
for k in ['response','calendar','slot_contract','policy']:
    e=clone(BASE);e['generation'][k]=None;add('null-generation-'+k,e,reason='invalid_evidence',valid=False)
for name,path,value in [('null-status',['status'],None),('wrong-fetch',['fetch','state'],42),('future-status',['status'],'future'),('future-fetch',['fetch','state'],'future'),('unsafe-ts',['as_of_ts'],9007199254740992),('negative-ts',['as_of_ts'],-1),('zero-ts',['as_of_ts'],0),('fractional-ts',['as_of_ts'],T+0.5),('wrong-market-date',['identity','trading_date'],'2026-09-08')]:
    e=clone(BASE);d=e
    for k in path[:-1]:d=d[k]
    d[path[-1]]=value;add(name,e,reason='invalid_evidence',valid=name=='wrong-market-date')
e=clone(BASE);e['schema_version']=2;add('future-schema',e,reason='unsupported_schema',valid=False)
e=clone(BASE);e['capabilities']=['future_capability.v99'];e['future']={'한글':['\u0000','a:b;'], 'opaque':'18446744073709551615'};add('future-fields-capability-preserved',e)
e=clone(BASE);e['fetch']['stop_reason']='provider_future_reason';add('open-fetch-reason',e)
e=clone(BASE);c=context(e);c['required_capabilities']=['provider_rows.v1'];add('required-capability-absent',e,c,reason='capability_missing')
add('context-absent',clone(BASE),False,reason='context_unavailable')
for k in IDENTITY:
    e=clone(BASE);c=context(e);c['identity'][k]=str(c['identity'][k])+'changed';add('context-identity-'+k,e,c,reason='identity_mismatch')
for k in GEN:
    e=clone(BASE);c=context(e);c['generation'][k]='changed';add('context-generation-'+k,e,c,reason='generation_changed')
for no_trade in [False,True]:
    e,c=positive(no_trade);add('verified-no-trade' if no_trade else 'verified-trade',e,c,status='available',reason=None,states=[e['slots'][0]['state']],complete=True,prefix=T+60,requirement='§4 actual independent synthetic proof authority')
for mutation in ['remove-proofs','remove-authority','hash-shaped-only','payload-tamper','contract-tamper','authority-identity','source-generation','price-basis','window-not-verified','proof-expired','row-tamper','single-tick','remove-capability']:
    e,c=positive()
    if mutation=='remove-proofs':e['proofs']=[]
    elif mutation in ['remove-authority','hash-shaped-only']:c['authorities']=[]
    elif mutation=='payload-tamper':c['authorities'][0]['payload_utf8']+='x'
    elif mutation=='contract-tamper':c['authorities'][0]['contract_utf8']+='x'
    elif mutation=='authority-identity':c['authorities'][0]['identity']['venue']='other'
    elif mutation=='source-generation':e['proofs'][0]['source_generation']='other'
    elif mutation=='price-basis':e['proofs'][0]['price_basis']='other'
    elif mutation=='window-not-verified':c['authorities'][0]['window_verified']=False
    elif mutation=='proof-expired':e['proofs'][0]['expires_at_ts']=T+120
    elif mutation=='row-tamper':c['rows'][0]['c']=100.5
    elif mutation=='single-tick':c['authorities'][0]['window_verified']=False;c['rows'][0]['v']=1
    elif mutation=='remove-capability':e['capabilities']=[]
    add(mutation,e,c,states=['unverified'],requirement='§4 positive evidence removal must degrade')
for name,state in [('sparse-unverified','unverified'),('legacy-complete-not-proof','verified_trade'),('zero-volume-not-no-trade','verified_trade')]:
    e=clone(BASE);e['slots']=[slot(e,state)];e['capture_coverage']='complete';c=context(e);c['rows']=[dict(ts=T,o=100,h=100,l=100,c=100,v=0)];add(name,e,c,states=['unverified'])
for name,change,reason in [('duplicate-slots','slots','duplicate_slots'),('duplicate-proofs','proofs','duplicate_proofs'),('duplicate-rows','rows','duplicate_rows')]:
    e,c=positive();d=c if change=='rows' else e;d[change].append(clone(d[change][0]));add(name,e,c,status='conflict',reason=reason)
e,c=positive();e['status']='conflict';e['slots'][0]['state']='conflict';add('explicit-conflict',e,c,status='conflict',reason='conflicting_evidence',states=['conflict'])
for field in ['state','kind','finality']:
    e,c=positive();e['slots'][0][field]='future';add('unknown-slot-'+field,e,c,reason='invalid_evidence',valid=False)
e,c=positive();e['proofs'][0]['kind']='future';add('unknown-proof-kind',e,c,reason='invalid_evidence',valid=False)
for field in schema['$defs']['slot']['required']:
    e,c=positive();del e['slots'][0][field];add('missing-slot-'+field,e,c,reason='invalid_evidence',valid=False)
for field in schema['$defs']['proof']['required']:
    e,c=positive();del e['proofs'][0][field];add('missing-proof-'+field,e,c,reason='invalid_evidence',valid=False)
e,c=positive();e['identity']['to_ts']=T+120;c['identity']=clone(e['identity']);c['authorities'][0]['identity']=clone(e['identity']);e['slots'].append(slot(e,'not_yet_expected',T+60,T+120));e['coverage']=dict(window_complete=False,verified_prefix_end_ts=T+60);e['as_of_ts']=T+90;c['calendar_slots']=[dict(slot_id=e['slots'][1]['slot_id'],state='not_yet_expected')];add('verified-prefix-future-tail',e,c,status='partial',states=['verified_trade','not_yet_expected'],prefix=T+60)
e,c=positive();e.update(truncated=True,next_from_ts=T+60,status='partial');e['coverage']['window_complete']=False;add('truncated-keeps-prefix',e,c,status='partial',states=['verified_trade'],prefix=T+60)
e=clone(BASE);x=slot(e,end=T);x['kind']='single_print';x['slot_id']=slot_id(e['identity'],x,e['generation']);e['slots']=[x];add('single-print-zero-width',e,states=['unverified'])
for name,market,start,date in [('kr-explicit-zone','KR','2026-09-09T00:00:00+00:00','2026-09-09'),('us-wrap-daytime','US','2026-09-09T00:00:00+00:00','2026-09-09'),('us-standard-time','US','2026-01-09T14:30:00+00:00','2026-01-09')]:
    e=clone(BASE);t=epoch(start);e['identity'].update(market=market,from_ts=t,to_ts=t+60,trading_date=date);e['as_of_ts']=t+120;add(name,e)
for name in ['reversed-window','source-time-future','fetch-time-future','fresh-without-fetch','wrong-slot-hash','wrong-row-ref']:
    e=clone(BASE)
    if name=='reversed-window':e['identity']['to_ts']=T
    elif name=='source-time-future':e['data_as_of_ts']=T+121
    elif name=='fetch-time-future':e['fetched_at_ts']=T+121
    elif name=='fresh-without-fetch':e['fresh_until_ts']=T+121
    else:
        e['slots']=[slot(e)];e['slots'][0]['slot_id' if name=='wrong-slot-hash' else 'row_ts']='wrong' if name=='wrong-slot-hash' else T+1
    add(name,e,reason='invalid_evidence')
for count in [4096,4097]:
    e=clone(BASE);e['slots']=[slot(e)]*count;add('slots-cap-'+str(count),e,status='conflict' if count==4096 else 'unavailable',reason='duplicate_slots' if count==4096 else 'invalid_evidence',valid=count==4096,requirement='§4.2 exact structural cap; duplicates intentionally semantic conflict')
for count in [1024,1025]:
    e,c=positive();e['slots']=[];e['proofs']=[{**e['proofs'][0],'id':f'p-{i}'}for i in range(count)];add('proofs-cap-'+str(count),e,c,reason='evidence_not_available' if count==1024 else 'invalid_evidence',valid=count==1024)
for size in [2097152,2097153]:
    e=clone(BASE);e['padding']='';raw=compact(e);e['padding']='x'*(size-len(raw.encode()));raw=compact(e);assert len(raw.encode())==size;add('bytes-cap-'+str(size),e,raw=raw,reason='evidence_not_available' if size==2097152 else 'invalid_evidence',requirement='§4.2 evidence byte cap does not truncate candles')
# Producer inputs carry actual fetch facts and return no envelope for missing required context.
for state in ['not_attempted','returned','failed','unknown']:
    e=clone(BASE);e['fetch']['state']=state;e['fetch']['stop_reason']='synthetic-'+state
    p=dict(identity=e['identity'],generation=e['generation'],as_of_ts=e['as_of_ts'],fetch=e['fetch'])
    CASES.append(dict(id='producer-'+state,producer=p,expect=dict(error=None,evidence=e),requirement='§4 unknown producer preserves actual fetch',provenance='synthetic',wire=None))
for k in ['response','calendar','slot_contract','policy']:
    p=dict(identity=IDENTITY,generation=clone(GEN),as_of_ts=T+120,fetch=BASE['fetch']);del p['generation'][k]
    CASES.append(dict(id='producer-missing-'+k,producer=p,expect=dict(error='generation_unavailable:'+k,evidence=None),requirement='§4 required generation cannot be fabricated',provenance='synthetic',wire=None))
for name,source,symbol in [('unicode-null',None,'한글\u0000S0:;'),('unicode-empty','','한글\u0000S0:;'),('unicode-source','한글','한글\u0000S0:;')]:
    ident=clone(IDENTITY);ident['symbol']=symbol;g=clone(GEN);g['source']=source;x=dict(ts=T,ts_end=T+60)
    CASES.append(dict(id='hash-'+name,hash=dict(identity=ident,slot=x,generation=g),expect=dict(slot_id=slot_id(ident,x,g)),requirement='§4 stable hash UTF8/null/domain/order',provenance='synthetic hash primitive; empty generation wire remains invalid',wire=None))
e=clone(BASE);add('integral-json-number',e,raw=compact(e).replace('"schema_version":1,','"schema_version":1.0,'))
e=clone(BASE);raw=compact(e)[:-1]+',"future_integer":18446744073709551615}';add('unknown-big-integer-raw-preserved',e,raw=raw)
e,c=positive();e['as_of_ts']=T+30;add('positive-window-not-settled',e,c,states=['unverified'])
e,c=positive();e['status']='conflict';add('conflict-summary-blocks-complete',e,c,status='conflict',reason='conflicting_evidence',states=['verified_trade'],prefix=T+60)
for state in ['missing','unverified','conflict','supply_unavailable','before_capture','not_yet_expected','known_closed','calendar_unknown']:
    e=clone(BASE);e['slots']=[slot(e,state)];c=context(e)
    actual='unverified' if state in ['before_capture','not_yet_expected','known_closed'] else state
    add('slot-state-'+state,e,c,status='conflict' if state=='conflict' else 'unavailable',reason='conflicting_evidence' if state=='conflict' else 'evidence_not_available',states=[actual])
e=clone(BASE);e['observation']=dict(job_epoch_id='synthetic-job',effective_start_ms=(T+60)*1000+1,capture_generation='synthetic-capture',state='observed_unverified',reason='single_trade_only');e['slots']=[slot(e,'before_capture')];c=context(e);c['observation_epoch']=clone(e['observation']);add('before-capture-trusted-epoch',e,c,states=['before_capture'])
x=clone(e);x['observation']['effective_start_ms']=T*1000+1;cc=clone(c);cc['observation_epoch']=clone(x['observation']);add('partial-start-not-before-capture',x,cc,states=['unverified'])
for key in schema['$defs']['observation']['required']:
    x=clone(e);del x['observation'][key];add('missing-observation-'+key,x,c,reason='invalid_evidence',valid=False)
x=clone(e);x['observation']['state']='future';add('future-observation-state',x,c,reason='invalid_evidence',valid=False)
e=clone(BASE);e['as_of_ts']=9007199254740991;add('safe-but-unrepresentable-market-epoch',e,reason='invalid_evidence')
e,c=positive();c['atomic_slots']=[];add('positive-atomic-authority-removed',e,c,states=['unverified'])
e,c=positive();e['slots'][0]['kind']='partial';add('positive-atomic-kind-tampered',e,c,states=['unverified'])
# R1–R5: independent review input bytes are retained, never decoded/re-encoded.
review_cases=json.loads((OUT/'review-regressions.json').read_text())
for case in review_cases:
    name=case['id'];raw=case.get('raw');c=case.get('context')
    if case.get('producer'):
        CASES.append(dict(id=name,producer=case['producer'],expect=dict(error='invalid_producer_context',evidence=None),requirement='R5 reject present wrong reason type',provenance=case['provenance'],wire=None));continue
    e=json.loads(raw);kwargs={}
    if name in ['review-sub-ulp-fraction-epoch','review-sub-ulp-fraction-schema','review-duplicate-required-type','review-future-lone-surrogate']:kwargs=dict(reason='invalid_evidence',valid=name not in ['review-sub-ulp-fraction-epoch','review-sub-ulp-fraction-schema'])
    elif name in ['review-row-fractional-ts','review-row-string-ts','review-proof-expiry-control','review-proof-expiry-wire-removed']:kwargs=dict(states=['unverified'])
    elif name=='review-no-trade-with-actual-trade':kwargs=dict(status='conflict',reason='conflicting_evidence',states=['conflict'])
    else:kwargs=dict(status='available',reason=None,states=['verified_trade'],complete=True,prefix=T+60)
    add(name,e,c,raw=raw,requirement='independent review '+name,**kwargs)
    CASES[-1]['provenance']=case['provenance']
# Exact numeric tokens, expiry, Unicode and positive-volume controls.
for token,valid in [('1788960720.0000000001',False),('17889607200000000001e-10',False),('1788960720.0',True),('17889607200e-1',True),('1e400',False),('1e-400',False),('9007199254740991.0000001',False)]:
    e,c=positive();raw=compact(e).replace('"as_of_ts":'+str(T+120),'"as_of_ts":'+token)
    add('repair-numeric-'+str(len(CASES)),e,c,raw=raw,reason=None if valid else 'invalid_evidence',status='available' if valid else 'unavailable',states=['verified_trade'] if valid else None,complete=valid,prefix=T+60 if valid else None,valid=valid)
for value in [None,T+119,T+120,T+121]:
    e,c=positive();e['proofs'][0]['expires_at_ts']=value;c['authorities'][0]['expires_at_ts']=value
    good=value is None or value>T+120
    add('repair-expiry-'+str(value),e,c,status='available' if good else 'unavailable',reason=None if good else 'evidence_not_available',states=['verified_trade' if good else 'unverified'],complete=good,prefix=T+60 if good else None)
for wire_value in [None,T+999]:
    e,c=positive();c['authorities'][0]['expires_at_ts']=T+119;e['proofs'][0]['expires_at_ts']=wire_value;add('repair-expiry-extension-'+str(wire_value),e,c,states=['unverified'])
e,c=positive(True);c['rows']=[dict(ts=T,o=100,h=100,l=100,c=100,v=0)];add('repair-no-trade-zero-volume-control',e,c,status='available',reason=None,states=['verified_no_trade'],complete=True,prefix=T+60)
for suffix,fragment,allowed in [('pair','"\\ud83d\\ude00"',True),('lone-low','"\\udc00"',False),('overflow','1e400',True),('underflow','1e-400',True)]:
    e,c=positive();raw=compact(e)[:-1]+',"future_extra":'+fragment+'}'
    add('repair-future-'+suffix,e,c,raw=raw,status='available' if allowed else 'unavailable',reason=None if allowed else 'invalid_evidence',states=['verified_trade'] if allowed else None,complete=allowed,prefix=T+60 if allowed else None)
e,c=positive();e['identity']['future_field']='wire extension';c['identity']['future_field']='context extension';c['authorities'][0]['identity']['future_field']='authority extension';add('repair-future-identity-opaque',e,c,status='available',reason=None,states=['verified_trade'],complete=True,prefix=T+60)
e,c=positive();c['identity']['from_ts']=float(T);c['authorities'][0]['identity']['from_ts']=float(T);add('repair-context-integral-number',e,c,status='available',reason=None,states=['verified_trade'],complete=True,prefix=T+60)
e,c=positive();del c['authorities'][0]['expires_at_ts'];add('repair-authority-expiry-missing',e,c,states=['unverified'])
e,c=positive();e['proofs'][0]['expires_at_ts']=T+121;c['authorities'][0]['expires_at_ts']=float(T+121);c['authorities'][0]['from_ts']=float(T);c['authorities'][0]['to_ts']=float(T+60)
for key in ['ts','ts_end','settled_at']:c['atomic_slots'][0][key]=float(c['atomic_slots'][0][key])
add('repair-authority-integral-numbers',e,c,status='available',reason=None,states=['verified_trade'],complete=True,prefix=T+60)
for containers in [128,129]:
    e,c=positive();raw=compact(e)[:-1]+',"future_nested":'+'['*(containers-1)+'null'+']'*(containers-1)+'}';allowed=containers==128
    add('repair-nesting-'+str(containers),e,c,raw=raw,status='available' if allowed else 'unavailable',reason=None if allowed else 'invalid_evidence',states=['verified_trade'] if allowed else None,complete=allowed,prefix=T+60 if allowed else None)
# Second independent review: retain every original raw/context/expect tuple.
for q in json.loads((OUT/'repair2-review-inputs.json').read_text()):
    name='repair2-independent-'+q['id'];raw=q['raw'];file=name+'.json';(OUT/file).write_text(raw,encoding='utf8')
    expect=clone(q['review_expect'])
    if q['id']=='null-observation-with-context':
        expect['slots']=[dict(slot_id=x['slot_id'],state='unverified')for x in json.loads(raw)['slots']];expect['wire_json']=raw
    valid=q['id'] not in ['negative-zero','fraction-tiny','positive-huge','near-one','future-trailing-comma']
    CASES.append(dict(id=name,wire=file,sha256=digest(raw),bytes=len(raw.encode()),context=q['context'],expect=expect,schema_valid=valid,requirement='R6/R7 and independent controls',provenance='synthetic independent unique-cases SHA256 28d41b99844c0f8552cc0cc5280146f947c07640c2a3aa856ac3e1ff5b12af8c'))
for key in ['ts','o','h','l','c','v']:
    e,c=positive();c['rows'][0][key]=float(c['rows'][0][key]);add('repair2-row-float-'+key,e,c,status='available',reason=None,states=['verified_trade'],complete=True,prefix=T+60)
    e,c=positive();c['rows'][0][key]+=1 if key=='ts' else 0.25;add('repair2-row-change-'+key,e,c,states=['unverified'])
e,c=positive();c['rows'][0]['revision']='01';c['authorities'][0]['rows'][0]['revision']='1';add('repair2-row-opaque-revision-not-number',e,c,states=['unverified'])
for mode in ['absent','null','different','both-null']:
    source=next(x for x in CASES if x['id']=='before-capture-trusted-epoch');e=json.loads((OUT/source['wire']).read_text());c=clone(source['context'])
    if mode=='absent':del c['observation_epoch']
    elif mode=='null':c['observation_epoch']=None
    elif mode=='different':c['observation_epoch']['job_epoch_id']='different'
    else:e['observation']=None;c['observation_epoch']=None
    add('repair2-observation-'+mode,e,c,states=['unverified'])
(OUT/'manifest.json').write_text(json.dumps(dict(schema_version=1,cases=CASES),ensure_ascii=False,indent=2)+'\n')
print(f'authored={len(CASES)} golden cases; expectations never read from implementation')
