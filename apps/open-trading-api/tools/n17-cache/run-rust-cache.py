#!/usr/bin/env python3
"""N17 bounded Rust/Go/FE cache contract suite; no configured server or broker.
Exact selections are fixed inputs. Zero selection, skip and uniform failure are
errors. A directory glob or another full module suite is not a substitute.
"""
import argparse, hashlib, json, os, re, subprocess, tempfile
from pathlib import Path
ROOT=Path(__file__).resolve().parents[4]
BASE=ROOT/'apps/open-trading-api'
REG=Path(__file__).with_name('rust-cache-selection.json')

def exact(actual,expected):
    assert expected and len(expected)==len(set(expected)), 'empty/duplicate expected selection'
    assert len(actual)==len(set(actual)) and set(actual)==set(expected), {'missing':sorted(set(expected)-set(actual)),'extra':sorted(set(actual)-set(expected))}
def zero_fail(text,count):
    assert count>0 and not re.search(r'(?m)^# (?:fail|skipped|cancelled) [1-9]',text),'empty/failed/skipped suite'
def main():
    parser=argparse.ArgumentParser();parser.add_argument('--list',action='store_true');parser.add_argument('--self-test',action='store_true');parser.add_argument('--r1',action='store_true');a=parser.parse_args();reg=json.loads(REG.read_text())
    has_go='go' in reg and 'ts_files' in reg
    if a.self_test:
        bad=[lambda:exact([],[]),lambda:exact([],['required']),lambda:zero_fail('# fail 1',1),lambda:zero_fail('# skipped 1',1)]
        for case in bad:
            try:case()
            except AssertionError:continue
            raise AssertionError('negative selection accepted')
        print('PASS selection negatives=4');return
    if a.r1:reg['rust']=reg['rust_r1']
    if a.r1 and a.list:print(json.dumps({'rust':reg['rust']},indent=2));return
    if a.list:
        listed={'rust':reg['rust']}
        if has_go:listed.update(go=reg['go'],ts_files=reg['ts_files'],ts_count=reg['ts_count'])
        print(json.dumps(listed,indent=2));return
    logs=Path(tempfile.mkdtemp(prefix='n17-rust-cache-suite-',dir=os.environ.get('N17_CACHE_LOG_ROOT')))
    env=dict(os.environ);env['CARGO_BUILD_JOBS']='2';env.setdefault('CARGO_TARGET_DIR',str(Path(tempfile.gettempdir())/'n17-rust-cache-cargo-target'))
    records=[]
    def run(name,args,cwd):
        result=subprocess.run(args,cwd=cwd,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        log=logs/(name+'.log');log.write_text(result.stdout+result.stderr)
        records.append({'name':name,'argv':args,'cwd':str(cwd),'exit':result.returncode,'log':str(log),'sha256':hashlib.sha256(log.read_bytes()).hexdigest()})
        assert result.returncode==0, f'{name}: exit {result.returncode}, {log}'
        return result.stdout
    for item in reg.get('fixtures',[]):
        p=ROOT/item['path'];assert hashlib.sha256(p.read_bytes()).hexdigest()==item['sha256'],str(p)
    core=BASE/'core-engine-rust';build=run('build',['cargo','test','--locked','--no-run','--message-format=json'],core)
    events=[json.loads(l) for l in build.splitlines() if l.startswith('{')]
    binaries=[d['executable'] for d in events if d.get('reason')=='compiler-artifact' and d.get('executable') and d['profile']['test']]
    assert len(binaries)==1;binary=binaries[0]
    listed=run('rust-list',[binary,'--list'],core);available=[l.removesuffix(': test') for l in listed.splitlines() if l.endswith(': test')]
    selected=[n for n in available if n in reg['rust'] or (not a.r1 and 'n17_rust_cache_' in n)];exact(selected,reg['rust'])
    for i,name in enumerate(reg['rust']):
        output=run(f'rust-{i:02}',[binary,name,'--exact','--nocapture'],core)
        assert re.search(r'test result: ok\. 1 passed; 0 failed; 0 ignored;',output),name
    if a.r1 or not has_go:
        result={'TZ':env.get('TZ',''),'binary':binary,'binary_sha256':hashlib.sha256(Path(binary).read_bytes()).hexdigest(),'selection_sha256':hashlib.sha256(REG.read_bytes()).hexdigest(),'rust_selected':len(reg['rust']),'skip':0,'records':records}
        (logs/'result.json').write_text(json.dumps(result,indent=2)+'\n');print(f'PASS {"R1 " if a.r1 else ""}Rust={len(reg["rust"])} skip=0 evidence={logs}');return
    go=BASE/'api-gateway-go';pattern='^('+'|'.join(reg['go'])+')$'
    listed=run('go-list',['go','test','./handlers','-list',pattern],go);exact([l for l in listed.splitlines() if l.startswith('Test')],reg['go'])
    output=run('go',['go','test','-race','-count=1','-json','./handlers','-run',pattern],go)
    events=[json.loads(l) for l in output.splitlines() if l.startswith('{')];assert not any(d.get('Action')in ['fail','skip'] for d in events)
    passed=[d['Test']for d in events if d.get('Action')=='pass' and d.get('Test')];exact([n for n in passed if '/'not in n],reg['go']);assert len(passed)==reg['go_cases'],passed
    front=BASE/'strategy_builder/frontend';output=run('ts',['node','--import','tsx','--test',*reg['ts_files']],front)
    count=int(re.search(r'(?m)^# tests (\d+)$',output).group(1));zero_fail(output,count);assert count==reg['ts_count']
    result={'TZ':env.get('TZ',''),'binary':binary,'binary_sha256':hashlib.sha256(Path(binary).read_bytes()).hexdigest(),'selection_sha256':hashlib.sha256(REG.read_bytes()).hexdigest(),'rust_selected':len(reg['rust']),'go_top':len(reg['go']),'go_cases':len(passed),'ts_count':count,'skip':0,'records':records}
    (logs/'result.json').write_text(json.dumps(result,indent=2)+'\n');print(f'PASS Rust={len(reg["rust"])} Go={len(passed)} (top={len(reg["go"])}) FE={count} skip=0 evidence={logs}')
if __name__=='__main__':main()
