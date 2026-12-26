#!/usr/bin/env python3
"""Run the actual offline language suites and cross-language raw roundtrips.
Only the new preparation surfaces are tested; this is not validate-all.
"""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
from decimal import Decimal
from jsonschema import Draft202012Validator, validators

ROOT = Path(__file__).resolve().parents[4]
BASE = ROOT / 'apps/open-trading-api'
CONTRACTS = BASE/'contracts'
FIX = CONTRACTS/'fixtures/intraday-evidence-v1'
LOG = Path(sys.argv[1]) if len(sys.argv)>1 else Path('/tmp/todo-execution-20260909')
PREFIX = LOG/('n160a-preparation'+('-'+sys.argv[2] if len(sys.argv)>2 else ''))
TARGET = Path(os.environ.get('N160A_CARGO_TARGET',str(LOG/'n160a-preparation-cargo-target')))
RUST = 'apps/open-trading-api/tools/n160a-preparation/rust/Cargo.toml'
HAS_GO = (BASE/'api-gateway-go/intraday').is_dir()
HAS_TS = (BASE/'strategy_builder/frontend/src/lib/api/intraday-evidence.test.ts').is_file()
TS = ['node','--import','./apps/open-trading-api/strategy_builder/frontend/node_modules/tsx/dist/loader.mjs','--test','apps/open-trading-api/strategy_builder/frontend/src/lib/api/intraday-evidence.test.ts']
GO = ['go','-C','apps/open-trading-api/api-gateway-go','test','./intraday','-count=1','-v']
ENV = {**os.environ,'N160A_CONTRACTS':str(CONTRACTS),'GOPROXY':'off','GOSUMDB':'off','CARGO_NET_OFFLINE':'true','CARGO_TARGET_DIR':str(TARGET),'CARGO_BUILD_JOBS':'2'}
records=[]
def run(name,args,extra=None):
    env={**ENV,**(extra or {})};log=Path(str(PREFIX)+'-'+name+'.log')
    with log.open('w') as out:
        out.write(json.dumps(dict(cwd=str(ROOT),argv=args,environment={k:env[k]for k in ['TZ','N160A_CONTRACTS','N160A_OUTPUT','N160A_INCOMING','GOPROXY','GOSUMDB','CARGO_NET_OFFLINE','CARGO_TARGET_DIR','CARGO_BUILD_JOBS']if k in env}))+'\n');out.flush()
        result=subprocess.run(args,cwd=ROOT,env=env,stdout=out,stderr=subprocess.STDOUT)
    Path(str(PREFIX)+'-'+name+'.exit').write_text(str(result.returncode)+'\n')
    records.append(dict(name=name,exit=result.returncode,log=str(log)))
    print(name,'exit',result.returncode,flush=True)
    if result.returncode:raise SystemExit(f'actual failed output preserved: {log}')

manifest=json.loads((FIX/'manifest.json').read_text())
schema=json.loads((CONTRACTS/'intraday-evidence-v1.schema.json').read_text())
Draft202012Validator.check_schema(schema);validator=validators.extend(Draft202012Validator,type_checker=Draft202012Validator.TYPE_CHECKER.redefine("integer",lambda checker,v: not isinstance(v,bool) and (isinstance(v,int) or isinstance(v,Decimal) and v.is_finite() and v==v.to_integral_value())))(schema)
selected=0
for case in manifest['cases']:
    if case.get('wire'):
        raw=(FIX/case['wire']).read_bytes();assert hashlib.sha256(raw).hexdigest()==case['sha256'],case['id'];assert len(raw)==case['bytes']
        try: valid=validator.is_valid(json.loads(raw,parse_float=Decimal))
        except (ValueError,UnicodeDecodeError):valid=False
        assert valid==case['schema_valid'],(case['id'],valid,case['schema_valid'])
        selected+=1
assert selected>0
Path(str(PREFIX)+'-schema.json').write_text(json.dumps(dict(selected=selected,passed=selected,failed=0,skipped=0,schema_sha256=hashlib.sha256((CONTRACTS/'intraday-evidence-v1.schema.json').read_bytes()).hexdigest()),indent=2)+'\n')
run('rust-test',['cargo','test','--offline','--locked','--manifest-path',RUST,'--','--nocapture'],{'TZ':'UTC'})
run('rust-build',['cargo','build','--offline','--locked','--manifest-path',RUST])
if HAS_GO:
    run('go-race',GO+['-race'],{'TZ':'UTC'})
languages=['rust']+(['go'] if HAS_GO else [])+(['ts'] if HAS_TS else [])
baseline=None
count=len(manifest['cases'])
for tag,tz in [('utc','UTC'),('kst','Asia/Seoul'),('et','America/New_York'),('utc14','Pacific/Kiritimati')]:
    outputs={}
    for lang in languages:
        out=str(PREFIX)+f'-{lang}-{tag}.json';outputs[lang]=out
        args=[str(TARGET/'debug/n160a-preparation'),str(CONTRACTS),out]if lang=='rust' else GO if lang=='go' else TS
        run(lang+'-'+tag,args,{'TZ':tz,'N160A_OUTPUT':out})
    values={lang:json.loads(Path(p).read_text())for lang,p in outputs.items()}
    # Projection is not used to persist unknown numeric values. Raw wire is the
    # roundtrip authority (including future integer literals beyond JS precision).
    cleaned={lang:{k:{f:v for f,v in row.items()if f!='evidence'}for k,row in value.items()}for lang,value in values.items()}
    assert len(cleaned['rust'])==count
    if HAS_GO and HAS_TS:
        assert cleaned['rust']==cleaned['go']==cleaned['ts'],f'language parity {tag}'
    elif HAS_GO:
        assert cleaned['rust']==cleaned['go'],f'language parity {tag}'
    elif HAS_TS:
        assert cleaned['rust']==cleaned['ts'],f'language parity {tag}'
    if baseline is None:baseline=cleaned['rust']
    else:assert baseline==cleaned['rust'],f'TZ changed values: {tz}'
    if tag=='utc':
        previous=outputs['rust']
        roundtrip_order=[lang for lang in ['go','ts','rust'] if lang in languages]
        for lang in roundtrip_order:
            out=str(PREFIX)+f'-roundtrip-{lang}.json'
            args=[str(TARGET/'debug/n160a-preparation'),str(CONTRACTS),out,previous]if lang=='rust' else GO if lang=='go' else TS
            run('roundtrip-'+lang,args,{'TZ':tz,'N160A_OUTPUT':out,'N160A_INCOMING':previous})
            replay=json.loads(Path(out).read_text())
            for name,row in baseline.items():
                if row.get('wire_json') is not None:
                    assert {k:v for k,v in replay[name].items()if k!='evidence'}==row,(lang,name)
            previous=out
edges=['Rust→Go','Go→TS','TS→Rust'] if HAS_GO and HAS_TS else (['Rust→Go'] if HAS_GO else (['Rust→TS'] if HAS_TS else []))
Path(str(PREFIX)+'-results.json').write_text(json.dumps(dict(golden_cases=count,schema_cases=selected,language_case_runs_per_timezone=count,languages=len(languages),timezones=4,tz_parity=True,cross_language_edges=edges,raw_roundtrip=True,records=records,production_connected=False),indent=2)+'\n')
print('PASS',count,f'goldens x {len(languages)} language(s) x 4 TZ;',len(edges),'actual cross-language roundtrip edges',flush=True)
