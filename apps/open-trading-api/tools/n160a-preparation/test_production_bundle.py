#!/usr/bin/env python3
"""Actual codegen CLI failure boundaries; only explicit local source copies."""
import hashlib,json,subprocess,sys,tempfile,shutil
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
reg=json.loads((ROOT/'contracts/intraday-evidence-bundle.inputs.json').read_bytes())
def call(root,*args):
 p=subprocess.run([sys.executable,str(root/'tools/codegen/gen_intraday_evidence_bundle.py'),*args],capture_output=True,text=True)
 return p
p=call(ROOT,'--check');assert p.returncode==0,p.stdout+p.stderr
outputs={name:hashlib.sha256((ROOT/name).read_bytes()).hexdigest()for name in reg['outputs']}
schema_out=next((name for name in reg['outputs']if name.endswith('generated/intraday-evidence/intraday-evidence-v1.schema.json')),None)
assert len(outputs)==len(reg['outputs'])
if schema_out is not None:
 assert outputs[schema_out]==hashlib.sha256((ROOT/reg['inputs'][0]).read_bytes()).hexdigest()
print(f'G01 PASS exact outputs={len(outputs)}' + (' schema unchanged' if schema_out is not None else ''))
with tempfile.TemporaryDirectory(prefix='n160a-bundle-fixture-')as d:
 root=Path(d)
 for name in reg['inputs']:
  dst=root/name;dst.parent.mkdir(parents=True,exist_ok=True);shutil.copyfile(ROOT/name,dst)
 assert call(root).returncode==0
 for id,action in [('G02','modify'),('G03','missing'),('G04','unexpected')]:
  out=root/reg['outputs'][1]
  if action=='modify':out.write_bytes(b'{}')
  elif action=='missing':out.unlink()
  else:(out.parent/'generated_intraday_unexpected.rs').write_bytes(b'{}')
  before={str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest()for p in root.rglob('*')if p.is_file()}
  result=call(root,'--check');assert result.returncode!=0,(id,result.stdout)
  after={str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest()for p in root.rglob('*')if p.is_file()}
  assert before==after,'--check wrote source/output'
  print(id,'PASS rejected',result.stdout.strip())
  if action=='unexpected':(out.parent/'generated_intraday_unexpected.rs').unlink()
  assert call(root).returncode==0
assert outputs=={name:hashlib.sha256((ROOT/name).read_bytes()).hexdigest()for name in reg['outputs']}
print('selected=4 passed=4 failed=0 skipped=0')
# G04 also proves zero-fixture intake and unsupported caller filters reject
# before launching language tools; this is the actual production runner.
with tempfile.TemporaryDirectory(prefix='n160a-runner-zero-') as d:
 root=Path(d);runner=root/'apps/open-trading-api/tools/n160a-preparation/run-production.py';runner.parent.mkdir(parents=True);shutil.copyfile(ROOT/'tools/n160a-preparation/run-production.py',runner)
 manifest=root/'apps/open-trading-api/contracts/fixtures/intraday-evidence-v1/production-manifest.json';manifest.parent.mkdir(parents=True);manifest.write_text('{"cases":[]}')
 rejected=subprocess.run([sys.executable,str(runner),'--list'],capture_output=True,text=True);assert rejected.returncode!=0 and 'fixture selection differs'in rejected.stderr
 rejected=subprocess.run([sys.executable,str(runner),'--filter','absent'],capture_output=True,text=True);assert rejected.returncode!=0 and 'unrecognized arguments'in rejected.stderr
print('G04 PASS actual runner zero-selection/unknown-filter rejected')
