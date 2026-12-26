#!/usr/bin/env python3
"""Focused N16 production runner; no full suite, live route or Docker access.
The fixed fixture set and positive actual test selections are independently
checked so an unknown filter/empty collection cannot be reported as a pass.
"""
import argparse,hashlib,json,os,re,subprocess,tempfile
from pathlib import Path
ROOT=Path(__file__).resolve().parents[4]
BASE=ROOT/'apps/open-trading-api'
FIX=BASE/'contracts/fixtures/intraday-evidence-v1'
HAS_GO=(BASE/'api-gateway-go/intraday').is_dir()
HAS_TS=(BASE/'strategy_builder/frontend').is_dir()
IDS=[f'{p}{n:02}'for p,count in [('B',8),('P',6),('T',8),('R',6),('C',6),('G',4)]for n in range(1,count+1)]
p=argparse.ArgumentParser();p.add_argument('--list',action='store_true');p.add_argument('--out',type=Path);a=p.parse_args()
man=json.loads((FIX/'production-manifest.json').read_bytes());assert [c['id']for c in man['cases']]==IDS,'fixture selection differs'
for c in man['cases']:
 raw=(FIX/c['path']).read_bytes();assert hashlib.sha256(raw).hexdigest()==c['sha256'],c['id'];assert json.loads(raw)['id']==c['id']
if a.list:
 listed={'selected':len(IDS),'ids':IDS,'rust_filter':'n160a_production_'}
 if HAS_GO:listed['go_filter']='TestN160aProduction|TestN160aBinding'
 if HAS_TS:listed['typescript_files']=['intraday-http.test.ts','live/intraday-evidence.test.ts']
 print(json.dumps(listed));raise SystemExit(0)
out=a.out or Path(tempfile.mkdtemp(prefix='n160a-production-run-'));out.mkdir(parents=True,exist_ok=True)
env={**os.environ,'GOPROXY':'off','GOSUMDB':'off','CARGO_NET_OFFLINE':'true','CARGO_BUILD_JOBS':'2'}
env.setdefault('CARGO_TARGET_DIR','/tmp/todo-execution-20260909/n160a-production-cargo-target')
records=[]
def run(name,args,cwd,kind):
 log=out/(name+'.log')
 with log.open('w')as f:
  f.write(json.dumps({'argv':args,'cwd':str(cwd),'TZ':env.get('TZ'),'fixture_manifest_sha256':hashlib.sha256((FIX/'production-manifest.json').read_bytes()).hexdigest()})+'\n');f.flush()
  result=subprocess.run(args,cwd=cwd,env=env,stdout=f,stderr=subprocess.STDOUT)
 text=log.read_text();assert result.returncode==0,f'{name} failed exit={result.returncode}: {log}'
 if kind=='rust':
  m=re.search(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored',text);assert m and int(m[1])>0 and (m.group(2),m.group(3))==('0','0'),text;count=int(m[1])
 elif kind=='go':
  count=len(re.findall(r'^--- PASS:',text,re.M));assert count>0 and '[no tests to run]'not in text and '--- FAIL:'not in text and '--- SKIP:'not in text,text
 elif kind=='ts':
  m=re.search(r'# pass (\d+)',text);assert m and int(m[1])>0 and re.search(r'# fail 0\b',text) and re.search(r'# skipped 0\b',text),text;count=int(m[1])
 else:count=4;assert 'selected=4 passed=4 failed=0 skipped=0'in text,text
 records.append({'name':name,'exit':0,'selected_tests':count,'log':str(log),'sha256':hashlib.sha256(log.read_bytes()).hexdigest()});print(name,'PASS selected',count,flush=True)
run('rust',['cargo','test','--offline','--locked','n160a_production_','--','--nocapture'],BASE/'core-engine-rust','rust')
if HAS_GO:run('go',['go','test','-race','./intraday','./handlers','-run','TestN160aProduction|TestN160aBinding','-count=1','-v'],BASE/'api-gateway-go','go')
if HAS_TS:run('ts',['node','--import','tsx','--test','src/lib/api/intraday-http.test.ts','src/components/markets/shared/desk/live/intraday-evidence.test.ts'],BASE/'strategy_builder/frontend','ts')
run('bundle',['python3',str(BASE/'tools/n160a-preparation/test_production_bundle.py')],ROOT,'bundle')
(out/'result.json').write_text(json.dumps({'fixture_selected':38,'fixture_ids':IDS,'TZ':env.get('TZ'),'records':records,'passed':True,'skipped':0},indent=2)+'\n')
print('selected_fixtures=38 failed=0 skipped=0 logs='+str(out))
