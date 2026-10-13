#!/usr/bin/env python3
"""U7 exact existing frontend consumer suite; no operational server or broker.
Missing/zero selections, skip and uniform failure are errors. UI screenshots
are produced separately by the existing N13 Playwright fixture environment.
"""
import json, os, re, subprocess, sys, tempfile, hashlib
from pathlib import Path
root=Path(__file__).resolve().parents[1]
selection=json.loads((root/'scripts/tests/n13-u7-selection.json').read_text())
def check(output):
    actual=re.findall(r'^# Subtest: (.+)$',output,re.M)
    assert selection['tests'] and sorted(actual)==sorted(selection['tests']),'selection drift/zero'
    for kind in ['fail','skipped','cancelled']:
        assert re.search(r'^# '+kind+r' 0$',output,re.M),kind
if '--list' in sys.argv:
    print(json.dumps(selection,ensure_ascii=False,indent=2));sys.exit(0)
if '--self-test' in sys.argv:
    for text in ['', '# Subtest: wrong\n# fail 0\n# skipped 0\n# cancelled 0', '\n'.join('# Subtest: '+n for n in selection['tests'])+'\n# fail 65\n# skipped 0\n# cancelled 0']:
        try:check(text)
        except AssertionError:continue
        raise AssertionError('bad selection accepted')
    print('PASS negative selection=3');sys.exit(0)
args=['node','--import','tsx','--test',*selection['files']]
cwd=root/'apps/open-trading-api/strategy_builder/frontend'
p=subprocess.run(args,cwd=cwd,text=True,stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
logroot=Path(os.environ.get('N13_U7_LOG_ROOT',tempfile.gettempdir()));logroot.mkdir(parents=True,exist_ok=True)
fd,name=tempfile.mkstemp(prefix='n13-u7-',suffix='.log',dir=logroot);os.close(fd);log=Path(name);log.write_text(p.stdout)
assert p.returncode==0,str(log)
check(p.stdout)
log.with_suffix('.json').write_text(json.dumps({'argv':args,'cwd':str(cwd),'TZ':os.environ.get('TZ'),'exit':p.returncode,'selected':len(selection['tests']),'skip':0,'log':str(log),'sha256':hashlib.sha256(log.read_bytes()).hexdigest()},indent=2)+'\n')
print(f'PASS U7 selected={len(selection["tests"])} skip=0 {log}')
