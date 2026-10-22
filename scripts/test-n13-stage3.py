#!/usr/bin/env python3
"""N13 stage3 owned state/DTO/native tests, exact fixed selection and offline inputs.
Go race results are checked; zero/skip/failure
cannot become a timezone PASS. Full services and UI execution are separate.
"""
import hashlib,json,os,re,subprocess,sys,tempfile,time
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
SELECTION=json.loads((ROOT/'scripts/tests/n13-stage3-selection.json').read_text())
def check_go(output,expected):
    events=[json.loads(x) for x in output.splitlines() if x.startswith('{')]
    assert expected and len(set(expected))==len(expected),'empty/duplicate selection'
    assert not any(e.get('Action') in ('fail','skip') for e in events),'Go fail/skip'
    actual=[e['Test'] for e in events if e.get('Action')=='pass' and 'Test' in e and '/' not in e['Test']]
    assert sorted(actual)==sorted(expected),'Go selection drift/zero'
if '--list' in sys.argv:
    print(json.dumps(SELECTION,ensure_ascii=False,indent=2));sys.exit(0)
if '--self-test' in sys.argv:
    controls=[(check_go,'', ['TestA']),(check_go,'{"Action":"pass","Test":"TestB"}', ['TestA']), (check_go,'{"Action":"fail","Test":"TestA"}', ['TestA']), (check_go,'{"Action":"skip","Test":"TestA"}', ['TestA'])]
    for fn,output,names in controls:
        try:fn(output,names)
        except AssertionError:continue
        raise AssertionError('invalid result accepted')
    check_go('{"Action":"pass","Test":"TestA"}', ['TestA'])
    print('PASS selection negative=4 positive=1');sys.exit(0)
LOG=Path(tempfile.mkdtemp(prefix='n13-stage3-',dir=os.environ.get('N13_STAGE3_LOG_ROOT',tempfile.gettempdir())))
records=[]
def run(name,argv,cwd,expected,checker):
    start=time.time();p=subprocess.run(argv,cwd=cwd,text=True,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,env={**os.environ,'GOPROXY':'off','GOSUMDB':'off','GOTOOLCHAIN':'local','GOMAXPROCS':'2'})
    log=LOG/(name+'.log');log.write_text(p.stdout)
    record={'name':name,'argv':argv,'cwd':str(cwd),'TZ':os.environ.get('TZ'),'started':start,'ended':time.time(),'exit':p.returncode,'expected':len(expected),'log':str(log),'sha256':hashlib.sha256(log.read_bytes()).hexdigest()};records.append(record)
    (LOG/'result.json').write_text(json.dumps(records,ensure_ascii=False,indent=2)+'\n')
    assert p.returncode==0,str(log)
    checker(p.stdout,expected);record.update(selected=len(expected),skip=0,result='PASS')
    (LOG/'result.json').write_text(json.dumps(records,ensure_ascii=False,indent=2)+'\n')
group=os.environ.get('N13_STAGE3_GROUP')
assert group is None or group in SELECTION['go'],'unknown group'
for package,v in SELECTION['go'].items():
    if group is not None and group!=package:continue
    pattern='^('+'|'.join(v['tests'])+')$'
    run(package,['go','test','-p','1','-race','-json','-count=1','-timeout=120s','./'+package,'-run',pattern],ROOT/'apps/open-trading-api/api-gateway-go',v['tests'],check_go)
print('PASS stage3 selected='+str(sum(r['selected'] for r in records))+' skip=0 '+str(LOG/'result.json'))
