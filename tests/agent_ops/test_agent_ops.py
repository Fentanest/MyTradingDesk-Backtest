from __future__ import annotations
import copy
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
# When installed: repo/tests/agent_ops/test_agent_ops.py -> repo/scripts.
SCRIPTS = ROOT / 'scripts'
sys.path.insert(0, str(SCRIPTS))
from jev_client import JevClient, JevError, choice, SUPPORT, MAX_BODY_BYTES, reject_secrets, NoRedirect
import agent_ops as ops
import codex_direct as cd
import gemini_research as gr


def answer(label, labels):
    others = max(1, len(labels)-1)
    return {'type':'choice', 'choice':label, 'confidence':.98,
            'probabilities':{k:(.98 if k==label else .02/others) for k in labels}}


class MockTransport:
    def __init__(self, verdict='supported', impact='local', coverage='supported', area='same'):
        self.verdict, self.impact, self.coverage, self.area = verdict, impact, coverage, area
        self.calls=[]
    def __call__(self, method, url, headers, body, timeout):
        self.calls.append((method, url, dict(headers), body, timeout))
        if method=='GET':
            return {'models':[{'name':'jev-1.13','description':'fixture','release_date':'2026-09-15'}]}
        payload=json.loads(body)
        answers={}
        for k,q in payload['questions'].items():
            selected=self.coverage if k=='coverage' else self.impact if k=='impact' else self.area if k=='boundary' else self.verdict
            answers[k]=answer(selected,q['criteria'])
        return {'model':'jev-1.13','answers':answers,'usage':{'input_tokens':120,'output_tokens':5}}


class JevProtocolTests(unittest.TestCase):
    def setUp(self):
        self.env=patch.dict(os.environ,{'TYPESAFE_API_KEY':'unit-test-key'},clear=False);self.env.start()
    def tearDown(self):self.env.stop()
    def test_official_endpoint_and_bearer(self):
        t=MockTransport();c=JevClient(transport=t);r=c.smoke()
        self.assertEqual(r['live_api'],'passed');m,u,h,b,_=t.calls[0]
        self.assertEqual(u,'https://api.typesafe.ai/v1/systemone');self.assertEqual(m,'POST')
        self.assertEqual(h['Authorization'],'Bearer unit-test-key')
        self.assertEqual(set(json.loads(b)),{'model','state','questions'})
    def test_models_endpoint(self):
        t=MockTransport();self.assertEqual(JevClient(transport=t).models()[0]['name'],'jev-1.13')
        self.assertEqual(t.calls[0][1],'https://api.typesafe.ai/v1/models')
    def test_missing_key(self):
        with patch.dict(os.environ,{'TYPESAFE_API_KEY':''}):
            with self.assertRaisesRegex(JevError,'MISSING_TYPESAFE'):JevClient(transport=MockTransport()).smoke()
    def test_invalid_key_no_value_echo(self):
        with patch.dict(os.environ,{'TYPESAFE_API_KEY':'DO NOT SHOW THIS'}):
            with self.assertRaises(JevError) as ex:JevClient(transport=MockTransport()).smoke()
            self.assertNotIn('DO NOT',str(ex.exception))
    def test_key_in_body_refused_before_network(self):
        t=MockTransport()
        with self.assertRaisesRegex(JevError,'SENSITIVE'):JevClient(transport=t).system_one('unit-test-key',{'a':choice('?',SUPPORT)})
        self.assertFalse(t.calls)
    def test_private_key_blocked(self):
        with self.assertRaises(JevError):reject_secrets('-----BEGIN PRIVATE KEY----- abc')
    def test_oversize_not_truncated(self):
        t=MockTransport()
        with self.assertRaisesRegex(JevError,'TOO_LARGE'):JevClient(transport=t).system_one('x'*MAX_BODY_BYTES,{'a':choice('?',SUPPORT)})
        self.assertFalse(t.calls)
    def test_no_missing_answer_pass(self):
        with self.assertRaisesRegex(JevError,'MISSING_OR_EXTRA'):
            JevClient(transport=lambda *x:{'model':'jev-1.13','answers':{},'usage':{'input_tokens':1,'output_tokens':1}}).smoke()
    def test_invalid_probabilities(self):
        t=MockTransport()
        def bad(*a):
            r=t(*a);r['answers']['smoke']['probabilities']['supported']=float('nan');return r
        with self.assertRaisesRegex(JevError,'PROBABILITY'):JevClient(transport=bad).smoke()
    def test_probability_sum(self):
        t=MockTransport()
        def bad(*a):
            r=t(*a);r['answers']['smoke']['probabilities']['supported']=.2;return r
        with self.assertRaisesRegex(JevError,'INCONSISTENT'):JevClient(transport=bad).smoke()
    def test_pinned_model_mismatch(self):
        with self.assertRaisesRegex(JevError,'PINNED_MODEL'):JevClient('jev-1.12',transport=MockTransport()).smoke()
    def test_wrong_usage_rejected(self):
        t=MockTransport()
        def bad(*a):r=t(*a);r['usage']['input_tokens']='120';return r
        with self.assertRaisesRegex(JevError,'INVALID_USAGE'):JevClient(transport=bad).smoke()
    def test_nonjev_provider_not_allowed(self):
        with self.assertRaises(JevError):JevClient('other-model')
    def test_timeout_validation(self):
        with self.assertRaises(JevError):JevClient(timeout=0)
    def test_response_redirect_refused(self):
        with self.assertRaisesRegex(JevError,'REDIRECT'):NoRedirect().redirect_request(None,None,302,'',{},'https://elsewhere.example')
    def test_transport_exception_redacted(self):
        def bad(*a):raise OSError('unit-test-key')
        with self.assertRaises(JevError) as ex:JevClient(transport=bad).smoke()
        self.assertNotIn('unit-test-key',str(ex.exception))
    def test_wrong_smoke_label(self):
        with self.assertRaisesRegex(JevError,'SMOKE'):JevClient(transport=MockTransport(verdict='contradicted')).smoke()


class RepoFixture(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.root=Path(self.temp.name)/'repo';self.root.mkdir()
        self.git('init','-q');self.git('config','user.email','fixture@example.invalid');self.git('config','user.name','Fixture')
        (self.root/'docs').mkdir();(self.root/'src').mkdir()
        self.config={'schema_version':1,'project':'Fixture','models':{'gemini':'gemini-3.8-flash','implementation':'gpt-6-sol','review':'gpt-6-astra','research':'gpt-5.6-terra'},'jev':{'model':'jev-latest','support_probability_floor':.8},'review':{'max_tasks':5,'max_lines':800},'line_count_exclude_globs':['vendor/**'],'high_risk_paths':[{'glob':'src/orders.py','reason':'order_safety'}]}
        self.write_config()
        (self.root/'src/search.py').write_text('def search():\n    return 1\n')
        (self.root/'plan.md').write_text('# Approved plan\nReturn 2 from search.\n')
        (self.root/'.gitignore').write_text('docs/jobs/todo/\n__pycache__/\n')
        self.git('add','.');self.git('commit','-qm','base');self.base=self.git('rev-parse','HEAD')
        self.task={'schema_version':1,'task_id':'T1','batch_id':'B1','area':'search','request_mode':'plan-and-implement','implementation_authorized':True,'base_commit':self.base,
            'approved_plan':{'path':'plan.md','sha256':cd.digest((self.root/'plan.md').read_bytes()),'start_line':1,'end_line':2},
            'requirements':[{'id':'R1','text':'Return 2 from search.','evidence':[{'path':'src/search.py','start_line':1,'end_line':2}]}],
            'tests':[],'no_tests_reason':'Synthetic protocol fixture; the real tests are this suite.'}
        (self.root/'src/search.py').write_text('def search():\n    return 2\n')
        self.env=patch.dict(os.environ,{'TYPESAFE_API_KEY':'unit-test-key'},clear=False);self.env.start()
    def tearDown(self):self.env.stop();self.temp.cleanup()
    def git(self,*args):
        p=subprocess.run(['git',*args],cwd=self.root,text=True,capture_output=True,check=True);return p.stdout.strip()
    def write_config(self):(self.root/'docs/agent-ops-config.json').write_text(json.dumps(self.config))
    def client(self,**kw):return JevClient(transport=MockTransport(**kw))


class EvidenceAndQueueTests(RepoFixture):
    def test_supported_accumulates(self):
        r=ops.check_task(self.root,self.task,self.client());self.assertEqual(r['action'],'continue_accumulating')
        self.assertEqual(r['status'],'implementation_done_review_pending');self.assertTrue(r['not_a_formal_review'])
    def test_repeated_check_deduplicates(self):
        t=MockTransport();c=JevClient(transport=t)
        ops.check_task(self.root,self.task,c);n=len(t.calls)
        r=ops.check_task(self.root,self.task,c);self.assertTrue(r['deduplicated']);self.assertEqual(len(t.calls),n)
    def test_changed_bytes_recheck(self):
        t=MockTransport();c=JevClient(transport=t);ops.check_task(self.root,self.task,c);n=len(t.calls)
        (self.root/'src/search.py').write_text('def search():\n    return 3\n')
        ops.check_task(self.root,self.task,c);self.assertGreater(len(t.calls),n)
    def test_commit_same_bytes_does_not_invalidate(self):
        t=MockTransport();c=JevClient(transport=t);ops.check_task(self.root,self.task,c);n=len(t.calls)
        self.git('add','src/search.py');self.git('commit','-qm','preserve')
        r=ops.check_task(self.root,self.task,c);self.assertTrue(r['deduplicated']);self.assertEqual(len(t.calls),n)
    def test_plan_hash_mutation_blocks(self):
        (self.root/'plan.md').write_text('Changed approval\nReturn 1\n')
        with self.assertRaisesRegex(ops.OpsError,'APPROVED_PLAN_CHANGED'):ops.check_task(self.root,self.task,self.client())
    def test_requirement_weaken_in_place_blocks(self):
        ops.check_task(self.root,self.task,self.client());task=copy.deepcopy(self.task);task['requirements'][0]['text']='Anything is fine'
        with self.assertRaisesRegex(ops.OpsError,'CONTRACT_CHANGED'):ops.check_task(self.root,task,self.client())
    def test_plan_only_no_implementation_record(self):
        self.task['request_mode']='plan-only'
        with self.assertRaisesRegex(ops.OpsError,'plan-only'):ops.check_task(self.root,self.task,self.client())
    def test_contradiction_requests_narrow_repair(self):
        r=ops.check_task(self.root,self.task,self.client(verdict='contradicted'));self.assertEqual(r['action'],'repair_or_run_required_tests')
    def test_insufficient_requests_evidence(self):
        r=ops.check_task(self.root,self.task,self.client(verdict='insufficient'));self.assertEqual(r['action'],'collect_evidence')
    def test_coverage_not_assumed_from_implementer(self):
        r=ops.check_task(self.root,self.task,self.client(coverage='contradicted'));self.assertEqual(r['action'],'collect_evidence')
    def test_unknown_impact_not_green(self):
        r=ops.check_task(self.root,self.task,self.client(impact='unknown'));self.assertEqual(r['action'],'collect_evidence')
    def test_shared_impact_early_review(self):
        r=ops.check_task(self.root,self.task,self.client(impact='shared_or_high_risk'));self.assertEqual(r['action'],'review_required')
    def test_hard_risk_not_overridden_by_model(self):
        (self.root/'src/orders.py').write_text('order=1\n')
        r=ops.check_task(self.root,self.task,self.client());self.assertIn('order_safety',r['review_reasons'])
    def test_five_tasks_not_five_commits(self):
        for i in range(5):
            task=copy.deepcopy(self.task);task['task_id']=f'T{i}'
            r=ops.check_task(self.root,task,self.client())
        self.assertEqual(r['action'],'review_required');self.assertEqual(r['pending_tasks'],5)
    def test_line_count_triggers(self):
        (self.root/'src/search.py').write_text('def search():\n    return 2\n'+'# explanation\n'*801)
        r=ops.check_task(self.root,self.task,self.client());self.assertIn('line_limit',r['review_reasons'])
    def test_vendor_count_exclusion_not_risk_waiver(self):
        (self.root/'vendor').mkdir();(self.root/'vendor/x.js').write_text('x\n'*900)
        n,excluded=ops.substantive_lines(self.root,self.base,self.config)
        self.assertLess(n,800);self.assertIn('vendor/x.js',excluded)
    def test_final_boundary_always_review(self):
        ops.check_task(self.root,self.task,self.client())
        self.assertEqual(ops.boundary(self.root,'B1','final')['action'],'review_required')
    def test_same_area_can_continue(self):
        ops.check_task(self.root,self.task,self.client())
        r=ops.boundary(self.root,'B1','area','same feature',self.client(area='same'));self.assertEqual(r['action'],'continue_accumulating')
    def test_different_area_closes(self):
        ops.check_task(self.root,self.task,self.client())
        r=ops.boundary(self.root,'B1','area','another feature',self.client(area='different'));self.assertEqual(r['action'],'review_required')
    def test_unknown_area_does_not_waive_review(self):
        ops.check_task(self.root,self.task,self.client())
        self.assertEqual(ops.boundary(self.root,'B1','area','?',self.client(area='unknown'))['action'],'review_required')
    def test_env_file_never_read(self):
        (self.root/'.env').write_text('danger')
        with self.assertRaisesRegex(ops.OpsError,'SENSITIVE_PATH'):ops.read_source(self.root,'.env')
    def test_operational_data_never_read(self):
        with self.assertRaisesRegex(ops.OpsError,'SENSITIVE_PATH'):ops.read_source(self.root,'data/users.json')
    def test_path_traversal(self):
        with self.assertRaises(ops.OpsError):ops.source_path(self.root,'../secret')
    def test_symlink_escape(self):
        (self.root/'src/link').symlink_to('/etc/passwd')
        with self.assertRaisesRegex(ops.OpsError,'SYMLINK'):ops.read_source(self.root,'src/link')
    def test_invalid_line_range(self):
        with self.assertRaisesRegex(ops.OpsError,'RANGE'):ops.excerpt(self.root,{'path':'src/search.py','start_line':1,'end_line':99})
    def test_duplicate_requirement(self):
        self.task['requirements'].append(copy.deepcopy(self.task['requirements'][0]))
        with self.assertRaisesRegex(ops.OpsError,'DUPLICATE'):ops.validate_task(self.root,self.task)
    def test_reserved_question_id(self):
        self.task['requirements'][0]['id']='impact'
        with self.assertRaisesRegex(ops.OpsError,'RESERVED'):ops.validate_task(self.root,self.task)
    def test_gemini_must_be_the_configured_model(self):
        self.config['models']['gemini']='gemini-3.1-pro';self.write_config()
        with self.assertRaisesRegex(ops.OpsError,'GEMINI_MUST'):ops.load_config(self.root)
    def test_missing_required_test_prevents_api_spend(self):
        self.task['tests']=[{'id':'u1','input_paths':['src/search.py']}]
        t=MockTransport();r=ops.check_task(self.root,self.task,JevClient(transport=t))
        self.assertFalse(t.calls);self.assertEqual(r['action'],'repair_or_run_required_tests')
    def test_actual_test_receipt(self):
        self.task['tests']=[{'id':'u1','input_paths':['src/search.py']}]
        receipt=ops.run_test(self.root,self.task,'u1',[sys.executable,'-c','print("Ran 2 tests")'],'unit',10)
        self.assertTrue(receipt['passed']);self.assertEqual(receipt['selected_count'],2)
        self.assertEqual(ops.valid_tests(self.root,self.task)[1],[])
    def test_zero_test_not_pass(self):
        self.task['tests']=[{'id':'u1','input_paths':['src/search.py']}]
        receipt=ops.run_test(self.root,self.task,'u1',[sys.executable,'-c','print("Ran 0 tests")'],'unit',10)
        self.assertFalse(receipt['passed'])
    def test_stale_test_invalidated(self):
        self.task['tests']=[{'id':'u1','input_paths':['src/search.py']}]
        ops.run_test(self.root,self.task,'u1',[sys.executable,'-c','print("Ran 2 tests")'],'unit',10)
        (self.root/'src/search.py').write_text('def search():\n    return 3\n')
        self.assertEqual(ops.valid_tests(self.root,self.task)[1],['u1'])
    def test_missing_test_log_invalidated(self):
        self.task['tests']=[{'id':'u1','input_paths':['src/search.py']}]
        r=ops.run_test(self.root,self.task,'u1',[sys.executable,'-c','print("Ran 2 tests")'],'unit',10)
        Path(r['log_path']).unlink();self.assertEqual(ops.valid_tests(self.root,self.task)[1],['u1'])
    def test_state_outside_tracked_source(self):
        ops.check_task(self.root,self.task,self.client())
        self.assertTrue((cd.state_home(self.root)/'reviews.json').is_file())
        self.assertNotIn('agent-ops',self.git('status','--porcelain'))
    def test_review_requires_separate_worktree(self):
        ops.check_task(self.root,self.task,self.client());ops.boundary(self.root,'B1','final')
        with self.assertRaisesRegex(ops.OpsError,'SEPARATE'):ops.dispatch_review(self.root,'B1',str(self.root))


class DispatchContractTests(RepoFixture):
    def request(self):
        p=self.root/'instruction.txt';p.write_text('Do not run `echo HACK`; $() is source text.')
        return {'task_id':'new-task','role':'review','execution':'research','workspace':str(self.root),
                'prompt_file':str(p),'approval_reference':'approved plan review','request_mode':'plan-only','implementation_authorized':False}
    def test_implementation_needs_authorization(self):
        r=self.request();r.update(role='implementation',execution='implementation')
        with self.assertRaisesRegex(cd.DispatchError,'NOT_AUTHORIZED'):cd.dispatch(self.root,r,self.config)
    def test_luna_fallback_needs_quota(self):
        r=self.request();r['role']='research'
        with self.assertRaisesRegex(cd.DispatchError,'QUOTA'):cd.dispatch(self.root,r,self.config)
    def test_luna_fallback_needs_evidence(self):
        r=self.request();r.update(role='research',fallback_reason='gemini_quota_exceeded')
        with self.assertRaisesRegex(cd.DispatchError,'EVIDENCE'):cd.dispatch(self.root,r,self.config)
    def test_execution_not_model_identity(self):
        r=self.request();r['execution']='implementation'
        with self.assertRaisesRegex(cd.DispatchError,'ROLE_MISMATCH'):cd.dispatch(self.root,r,self.config)
    def test_native_request_metadata(self):
        record={'request':{'model':'gpt-6-astra','cwd':'/work'},'workspaceRoot':'/work','write':True,'threadId':'abcd-12345678','sessionId':'not-codex'}
        self.assertEqual(cd.requested_fields(record),('gpt-6-astra','/work',True,'abcd-12345678'))
    def test_model_mismatch_immediate(self):
        rec={'request':{'model':'wrong'},'workspaceRoot':str(self.root),'write':False}
        with patch.object(cd,'job_data',return_value=rec):
            with self.assertRaisesRegex(cd.DispatchError,'MODEL_MISMATCH'):cd.verify_job(Path('/plugin'),self.root,'task-1','gpt-6-astra',False,{},timeout=0)
    def test_cwd_mismatch_immediate(self):
        rec={'request':{'model':'gpt-6-astra'},'workspaceRoot':'/wrong','write':False}
        with patch.object(cd,'job_data',return_value=rec):
            with self.assertRaisesRegex(cd.DispatchError,'CWD_MISMATCH'):cd.verify_job(Path('/plugin'),self.root,'task-1','gpt-6-astra',False,{},timeout=0)
    def test_write_mismatch_immediate(self):
        rec={'request':{'model':'gpt-6-astra'},'workspaceRoot':str(self.root),'write':False}
        with patch.object(cd,'job_data',return_value=rec):
            with self.assertRaisesRegex(cd.DispatchError,'WRITE_MISMATCH'):cd.verify_job(Path('/plugin'),self.root,'task-1','gpt-6-astra',True,{},timeout=0)
    def test_actual_model_checked_not_only_requested(self):
        rec={'request':{'model':'gpt-6-astra'},'workspaceRoot':str(self.root),'write':False,'threadId':'abcdef-1234'}
        with patch.object(cd,'job_data',return_value=rec),patch.object(cd,'observed_turn',return_value={'model':'wrong','cwd':str(self.root),'sandbox_policy':{'type':'read-only'}}):
            with self.assertRaisesRegex(cd.DispatchError,'ACTUAL_SESSION_MODEL'):cd.verify_job(Path('/plugin'),self.root,'task-1','gpt-6-astra',False,{},timeout=0)
    def test_unverified_actual_session_not_passed(self):
        rec={'request':{'model':'gpt-6-astra'},'workspaceRoot':str(self.root),'write':False}
        with patch.object(cd,'job_data',return_value=rec):
            with self.assertRaisesRegex(cd.DispatchError,'UNVERIFIED'):cd.verify_job(Path('/plugin'),self.root,'task-1','gpt-6-astra',False,{},timeout=0)
    def test_danger_full_access_not_accepted(self):
        rec={'request':{'model':'gpt-6-astra'},'workspaceRoot':str(self.root),'write':True,'threadId':'abcdef-1234'}
        with patch.object(cd,'job_data',return_value=rec),patch.object(cd,'observed_turn',return_value={'model':'gpt-6-astra','cwd':str(self.root),'sandbox_policy':{'type':'danger-full-access'}}):
            with self.assertRaisesRegex(cd.DispatchError,'SANDBOX'):cd.verify_job(Path('/plugin'),self.root,'task-1','gpt-6-astra',True,{},timeout=0)
    def test_gemini_model_always_explicit(self):
        cmd=gr.build_argv(self.root,'abc',90,Path('/log'))
        self.assertEqual(cmd[cmd.index('--model')+1],'gemini-4-argon-high');self.assertNotIn('--mode',cmd)
    def test_gemini_shell_allowed(self):
        self.assertIn('셸·git 읽기·검색',gr.HEADER);self.assertIn('운영',gr.HEADER)
    def test_no_plaintext_key_in_generated_config(self):
        self.assertNotIn('unit-test-key',(self.root/'docs/agent-ops-config.json').read_text())
    def test_unknown_plugin_does_not_guess(self):
        with self.assertRaisesRegex(cd.DispatchError,'PLUGIN_ROOT_NOT_UNIQUE'):cd.find_plugin(str(self.root/'missing'))
    def test_finished_report_does_not_authorize_deployment(self):
        # Exercise finish on a fixed candidate and a valid report, without a paid runtime.
        ops.check_task(self.root,self.task,self.client());ops.boundary(self.root,'B1','final')
        self.git('add','.');self.git('commit','-qm','candidate');candidate=self.git('rev-parse','HEAD')
        review=Path(self.temp.name)/'review';self.git('worktree','add','--detach',str(review),candidate)
        fake={'status':'running','job_id':'task-fixture-1','key':'dispatch-key'}
        with patch.object(ops,'dispatch',return_value=fake):
            rec=ops.dispatch_review(self.root,'B1',str(review))
        report={'schema_version':1,'review_key':rec['key'],'candidate_commit':candidate,'target_digest':rec['target_digest'],'verdict':'passed','findings':[],'evidence':[{'path':'src/search.py','reason':'fixture review'}],'missing_required':[]}
        cd.atomic_json(Path(rec['report_path']),report)
        with patch.object(ops,'inspect_job',return_value={'execution_terminal':True,'native_status':'completed'}):
            r=ops.finish_review(self.root,'B1','task-fixture-1')
        self.assertFalse(r['deployment_authorized']);self.assertEqual(r['final_claude_approval'],'still_required')
        self.assertEqual(r['remaining_tasks'],0)
    def test_failed_runtime_cannot_apply_pass_report(self):
        with patch.object(ops,'inspect_job',return_value={'execution_terminal':True,'native_status':'failed'}):
            with self.assertRaisesRegex(ops.OpsError,'DID_NOT_COMPLETE'):ops.finish_review(self.root,'B1','task-test-1')



class RealSubprocessDispatchTests(RepoFixture):
    """Runs a local fake companion through Node; no Codex model is invoked."""
    def setUp(self):
        super().setUp()
        if not shutil.which('node'): self.skipTest('node is needed only for the fake-plugin integration test')
        self.plugin=Path(self.temp.name)/'plugin'
        (self.plugin/'scripts/lib').mkdir(parents=True);(self.plugin/'agents').mkdir()
        (self.plugin/'agents/codex-rescue.md').write_text('Forward to codex-companion. --model --write --fresh --background')
        (self.plugin/'scripts/lib/state.mjs').write_text('''import path from 'node:path';import crypto from 'node:crypto';
export function resolveJobsDir(cwd){return path.join(process.env.CLAUDE_PLUGIN_DATA,crypto.createHash('sha256').update(cwd).digest('hex'), 'jobs');}''')
        (self.plugin/'scripts/codex-companion.mjs').write_text('''// Supports --model --write --fresh --background --prompt-file --cwd --json
import fs from 'node:fs';import path from 'node:path';import {resolveJobsDir} from './lib/state.mjs';
const a=process.argv.slice(2),op=a[0];function opt(n){return a[a.indexOf(n)+1]};
const cwd=opt('--cwd'),dir=resolveJobsDir(cwd);fs.mkdirSync(dir,{recursive:true});
const jid='task-fixture123',file=path.join(dir,jid+'.json');
if(op==='task'){
 const model=opt('--model'),write=a.includes('--write'),thread='11111111-2222-3333-4444-555555555555';
 const r={id:jid,request:{model,cwd,write},workspaceRoot:cwd,write,threadId:thread,status:'running'};
 fs.writeFileSync(file,JSON.stringify(r));
 const session=path.join(process.env.CODEX_HOME,'sessions','2026','09','22');fs.mkdirSync(session,{recursive:true});
 fs.writeFileSync(path.join(session,'rollout-'+thread+'.jsonl'),JSON.stringify({type:'turn_context',payload:{model:process.env.FAKE_ACTUAL_MODEL||model,cwd,sandbox_policy:{type:write?'workspace-write':'read-only',writable_roots:write?[cwd]:[]}}})+'\\n');
 const prompt=fs.readFileSync(opt('--prompt-file'),'utf8');fs.writeFileSync(path.join(dir,'received-prompt.txt'),prompt);
 console.log(JSON.stringify({jobId:jid,status:'queued'}));
}else if(op==='cancel'){const r=JSON.parse(fs.readFileSync(file));r.status='cancelled';fs.writeFileSync(file,JSON.stringify(r));console.log(JSON.stringify({jobId:jid,status:'cancelled'}));}
else{console.log(fs.readFileSync(file,'utf8'));}
''')
        self.fakeenv=patch.dict(os.environ,{'CLAUDE_PLUGIN_DATA':str(Path(self.temp.name)/'plugin-state'),'CODEX_HOME':str(Path(self.temp.name)/'codex-home')},clear=False);self.fakeenv.start()
    def tearDown(self):
        if hasattr(self,'fakeenv'):self.fakeenv.stop()
        super().tearDown()
    def req(self,role='review',execution='research',workspace=None):
        workspace=workspace or self.root
        p=workspace/'docs/jobs/todo/prompt.txt';p.parent.mkdir(parents=True,exist_ok=True)
        p.write_text('Literal text: `touch HACKED` and $(touch HACKED2), not shell code.\n')
        return {'task_id':'job-1','role':role,'execution':execution,'workspace':str(workspace),'prompt_file':str(p),
            'approval_reference':'fixture approved scope','request_mode':'plan-and-implement','implementation_authorized':role=='implementation'}
    def test_actual_node_argv_model_cwd_and_shell_literal(self):
        r=cd.dispatch(self.root,self.req(),self.config,str(self.plugin))
        self.assertTrue(r['verified']);self.assertEqual(r['model'],'gpt-6-astra');self.assertFalse(r['write'])
        self.assertEqual(r['workspace'],str(self.root));self.assertFalse((self.root/'HACKED').exists());self.assertFalse((self.root/'HACKED2').exists())
    def test_same_launch_cannot_duplicate(self):
        request=self.req();a=cd.dispatch(self.root,request,self.config,str(self.plugin));b=cd.dispatch(self.root,request,self.config,str(self.plugin))
        self.assertEqual(a['job_id'],b['job_id']);self.assertTrue(b['deduplicated'])
    def test_actual_model_mismatch_cancelled(self):
        with patch.dict(os.environ,{'FAKE_ACTUAL_MODEL':'wrong-model'}):
            r=cd.dispatch(self.root,self.req(),self.config,str(self.plugin))
        self.assertEqual(r['status'],'cancel_requested');self.assertIn('ACTUAL_SESSION_MODEL',r['error'])
        native=cd.job_data(self.plugin,self.root,r['job_id'],dict(os.environ));self.assertEqual(native['status'],'cancelled')
    def test_implementation_really_uses_its_worktree(self):
        work=Path(self.temp.name)/'implementation';self.git('worktree','add','-b','impl',str(work),self.base)
        request=self.req('implementation','implementation',work)
        r=cd.dispatch(self.root,request,self.config,str(self.plugin))
        self.assertTrue(r['write']);self.assertEqual(r['model'],'gpt-6-sol');self.assertEqual(r['workspace'],str(work))
    def test_hard_implementation_launches_astra_in_its_worktree(self):
        self.config['implementation_routing']={'tiers':{'hard':'gpt-6-astra'}}
        home=cd.state_home(self.root)/'routing';home.mkdir(parents=True,exist_ok=True)
        (home/'20260924-H1.json').write_text(json.dumps({'task_id':'H1','claude':'astra'}))
        work=Path(self.temp.name)/'hard';self.git('worktree','add','-b','hard',str(work),self.base)
        request=self.req('implementation','implementation',work);request.update(role='hard_implementation',routing_task_id='H1')
        r=cd.dispatch(self.root,request,self.config,str(self.plugin))
        self.assertTrue(r['verified']);self.assertTrue(r['write']);self.assertEqual(r['model'],'gpt-6-astra');self.assertEqual(r['workspace'],str(work))
    def test_failed_or_missing_plugin_no_fake_success(self):
        with self.assertRaises(cd.DispatchError):cd.dispatch(self.root,self.req(),self.config,str(self.plugin/'missing'))


class ReviewLifecycleTests(RepoFixture):
    def setup_review(self):
        ops.check_task(self.root,self.task,self.client());ops.boundary(self.root,'B1','final')
        self.git('add','.');self.git('commit','-qm','candidate');candidate=self.git('rev-parse','HEAD')
        review=Path(self.temp.name)/'review';self.git('worktree','add','--detach',str(review),candidate)
        with patch.object(ops,'dispatch',return_value={'status':'running','job_id':'task-lifecycle-1','key':'fake-dispatch'}):
            rec=ops.dispatch_review(self.root,'B1',str(review))
        report={'schema_version':1,'review_key':rec['key'],'candidate_commit':candidate,'target_digest':rec['target_digest'],'verdict':'passed','findings':[],'evidence':[{'path':'src/search.py','note':'fixture'}],'missing_required':[]}
        cd.atomic_json(Path(rec['report_path']),report)
        return review,rec,report
    def test_duplicate_review_does_not_call_dispatch(self):
        review,rec,_=self.setup_review()
        with patch.object(ops,'dispatch') as call:
            new=ops.dispatch_review(self.root,'B1',str(review))
        self.assertTrue(new['deduplicated']);call.assert_not_called()
    def test_new_task_during_old_review_stays_pending(self):
        _,rec,_=self.setup_review()
        t2=copy.deepcopy(self.task);t2['task_id']='T2'
        ops.check_task(self.root,t2,self.client())
        with patch.object(ops,'inspect_job',return_value={'execution_terminal':True,'native_status':'completed'}):
            result=ops.finish_review(self.root,'B1','task-lifecycle-1')
        self.assertEqual(result['remaining_tasks'],1)
        self.assertEqual(ops.summary_status(self.root)['batches']['B1']['pending_tasks'],['T2'])
    def test_review_source_mutation_blocks(self):
        review,rec,_=self.setup_review();(review/'src/search.py').write_text('def search():\n    return 99\n')
        with patch.object(ops,'inspect_job',return_value={'execution_terminal':True,'native_status':'completed'}):
            with self.assertRaisesRegex(ops.OpsError,'SOURCE_MUTATED'):ops.finish_review(self.root,'B1','task-lifecycle-1')
    def test_false_pass_missing_required_rejected(self):
        _,rec,report=self.setup_review();report['missing_required']=['unit evidence'];cd.atomic_json(Path(rec['report_path']),report)
        with patch.object(ops,'inspect_job',return_value={'execution_terminal':True,'native_status':'completed'}):
            with self.assertRaisesRegex(ops.OpsError,'INVALID_PASS'):ops.finish_review(self.root,'B1','task-lifecycle-1')
    def test_wrong_candidate_report_rejected(self):
        _,rec,report=self.setup_review();report['candidate_commit']='bad';cd.atomic_json(Path(rec['report_path']),report)
        with patch.object(ops,'inspect_job',return_value={'execution_terminal':True,'native_status':'completed'}):
            with self.assertRaisesRegex(ops.OpsError,'TARGET_MISMATCH'):ops.finish_review(self.root,'B1','task-lifecycle-1')
    def test_dirty_candidate_not_auto_reset(self):
        ops.check_task(self.root,self.task,self.client());ops.boundary(self.root,'B1','final')
        review=Path(self.temp.name)/'review';self.git('worktree','add','--detach',str(review),self.base)
        with self.assertRaisesRegex(ops.OpsError,'COMMITTED_CANDIDATE'):ops.dispatch_review(self.root,'B1',str(review))
        self.assertIn('return 2',(self.root/'src/search.py').read_text())

class PolicyRegressionTests(RepoFixture):
    def test_cached_answer_still_honors_new_final_boundary(self):
        transport=MockTransport();client=JevClient(transport=transport)
        ops.check_task(self.root,self.task,client);n=len(transport.calls)
        ops.boundary(self.root,'B1','final')
        r=ops.check_task(self.root,self.task,client)
        self.assertEqual(r['action'],'review_required');self.assertEqual(len(transport.calls),n)
    def test_test_kind_cannot_be_switched_to_bypass_zero_count(self):
        self.task['tests']=[{'id':'u1','input_paths':['src/search.py'],'kind':'unit'}]
        with self.assertRaisesRegex(ops.OpsError,'TEST_KIND_CONFLICT'):
            ops.run_test(self.root,self.task,'u1',[sys.executable,'-c','print("Ran 0 tests")'],'static',10)
    def test_environment_change_invalidates_receipt(self):
        self.task['tests']=[{'id':'u1','input_paths':['src/search.py']}]
        with patch.dict(os.environ,{'TZ':'UTC'}):
            ops.run_test(self.root,self.task,'u1',[sys.executable,'-c','print("Ran 2 tests")'],'unit',10)
        with patch.dict(os.environ,{'TZ':'Asia/Seoul'}):
            self.assertEqual(ops.valid_tests(self.root,self.task)[1],['u1'])
    def test_rust_multiple_binaries_do_not_look_like_zero_tests(self):
        text='test result: ok. 14 passed; 0 failed; 1 ignored;\ntest result: ok. 0 passed; 0 failed; 0 ignored;'
        self.assertEqual(ops.test_count(text,['cargo','test']),14)
    def test_snapshot_change_during_api_is_unverified(self):
        t=MockTransport();changed=[False]
        def transport(*a):
            res=t(*a)
            if not changed[0]:
                (self.root/'src/search.py').write_text('def search():\n    return 4\n');changed[0]=True
            return res
        r=ops.check_task(self.root,self.task,JevClient(transport=transport))
        self.assertIn('source_changed_during_assessment',r['errors']);self.assertEqual(r['action'],'collect_evidence')

if __name__ == '__main__':
    unittest.main()


class RoutingRecordTests(RepoFixture):
    """route-record / route-result: Jev tier is recorded beside Claude's decision (2026-09-24 rule)."""
    LOG = ('# Jev 구현 배정 기록\n\n## 누계\n\n| 기간 | 작업 수 | Jev·Claude 일치 | 결과 확인된 작업 | Sol 배정 후 수리 필요 |\n'
           '|---|---|---|---|---|\n| 2026-09-24 ~ | 0 | — | 0 | — |\n\n## 기록\n\n'
           '| 날짜 | 작업 ID | 계획 위치 | 작업 요약 | Jev (확률) | Claude 판정 · 이유 | 일치 | 실제 담당 | 결과 | 비고 |\n'
           '|---|---|---|---|---|---|---|---|---|---|\n\n## 참고\n\ntrailing section stays\n')
    def setUp(self):
        super().setUp()
        self.home=cd.state_home(self.root)/'routing';self.home.mkdir(parents=True,exist_ok=True)
        crit={k:f'{k} criterion' for k in ('sol','opus','astra','unclear')}
        (self.home/'criteria-routing-v1.json').write_text(json.dumps({'version':'routing-v1','instructions':'route it','criteria':crit}))
        self.log=self.root/'docs/jobs/todo/jev-routing-log.md';self.log.parent.mkdir(parents=True,exist_ok=True);self.log.write_text(self.LOG)
        (self.root/'docs/jobs/todo/plan.md').write_text('# plan\n- do the thing\n- 구현 완료 `abcdef12`\n- ✅ done\n- keep this\n')
        self.sleeps=[]
    class Fake:
        def __init__(self,label='opus',fail=None):self.label,self.fail,self.calls=label,fail,[]
        def system_one(self,state,questions):
            self.calls.append((state,questions))
            if self.fail:
                err=self.fail.pop(0) if isinstance(self.fail,list) else self.fail
                if err: raise err
            return {'model':'jev-fixture','answers':{'tier':answer(self.label,questions['tier']['criteria'])}}
    def record(self,tid='T1',claude='opus',client=None,**kw):
        args=dict(plan='docs/jobs/todo/plan.md:1-5',codes=['src/search.py:1'],base=self.base,claude=claude,
                  reason='r',implementer='Claude',summary='s')
        args.update(kw)
        return ops.route_record(self.root,self.config,tid,client=client or self.Fake(),sleep=self.sleeps.append,**args)
    def test_records_jev_beside_claude_and_updates_log(self):
        fake=self.Fake('opus');r=self.record(client=fake)
        self.assertEqual(r['status'],'recorded');self.assertTrue(r['agree'])
        rec=json.loads(next(self.home.glob('*-T1.json')).read_text())
        self.assertEqual(rec['claude'],'opus');self.assertEqual(rec['jev']['choice'],'opus');self.assertEqual(rec['base'],self.base)
        sent=fake.calls[0][0]['task']
        self.assertIn('keep this',sent);self.assertNotIn('abcdef12',sent);self.assertNotIn('✅',sent)
        self.assertEqual(rec['plan_lines_dropped_post_hoc'],2)
        self.assertIn('1: def search():',sent)  # code at the base commit, not the working tree
        self.assertIn('return 1',sent);self.assertNotIn('return 2',sent)
        log=self.log.read_text()
        self.assertIn('| T1 | plan.md:1-5 | s | **Opus**',log);self.assertIn('| ✔ |',log)
        self.assertIn('| 1 | 1/1 | 0 | 0/0 |',log);self.assertIn('trailing section stays',log)
    def test_disagreement_and_new_file(self):
        r=self.record(claude='astra',client=self.Fake('sol'),codes=['src/new_module.py:3'],new_files=['src/new_module.py'])
        self.assertFalse(r['agree']);rec=json.loads(next(self.home.glob('*-T1.json')).read_text())
        self.assertIn('(새 파일)',rec['input']);self.assertIn('| ✘ |',self.log.read_text())
    def test_overload_retried_once(self):
        fake=self.Fake('sol',fail=[JevError('JEV_HTTP_529; no automatic model switch or retry'),None])
        r=self.record(client=fake);self.assertEqual(r['status'],'recorded');self.assertEqual(self.sleeps,[15]);self.assertEqual(len(fake.calls),2)
    def test_jev_failure_still_records_claude(self):
        fake=self.Fake('sol',fail=JevError('JEV_INCONSISTENT_PROBABILITIES'))
        r=self.record(client=fake);self.assertEqual(r['status'],'recorded_without_jev')
        log=self.log.read_text();self.assertIn('| — |',log);self.assertIn('Jev 미기록: JEV_INCONSISTENT_PROBABILITIES',log)
        self.assertIn('| 1 | 0/0 |',log)
    def test_duplicate_task_refused(self):
        self.record()
        with self.assertRaisesRegex(ops.OpsError,'ROUTING_RECORD_EXISTS'):self.record()
    def test_code_budget_per_file(self):
        (self.root/'src/big.py').write_text(''.join(f'x{i} = {i}\n' for i in range(1,601)));self.git('add','.');self.git('commit','-qm','big')
        fake=self.Fake();self.record(client=fake,base='HEAD',codes=['src/big.py:10-590'])
        sent=fake.calls[0][0]['task'];self.assertEqual(sum(1 for l in sent.splitlines() if l.startswith(tuple(f'{d}' for d in range(10))) and ': x' in l),120)
    def test_sensitive_code_path_refused(self):
        with self.assertRaisesRegex(ops.OpsError,'SENSITIVE'):self.record(codes=['.env:1'])
    def test_result_fills_row_and_sol_repairs_count(self):
        self.record('T1',claude='sol',client=self.Fake('sol'));self.record('T2',claude='astra',client=self.Fake('astra'))
        ops.route_result(self.root,self.config,'T1','repaired','Astra 차단 1 → b')
        log=self.log.read_text();self.assertIn('수리 — Astra 차단 1 → b',log);self.assertIn('| 2 | 2/2 | 1 | 1/1 |',log)
        with self.assertRaisesRegex(ops.OpsError,'NOT_FOUND'):ops.route_result(self.root,self.config,'T9','clean','')

    def test_exact_task_id_for_result_and_duplicate(self):
        self.record('PREFIX-T1')
        with self.assertRaisesRegex(ops.OpsError,'NOT_FOUND'):ops.route_result(self.root,self.config,'T1','clean','')
        misleading=json.loads(next(self.home.glob('*-PREFIX-T1.json')).read_text())
        misleading['task_id']='DIFFERENT'
        (self.home/'20260924-T1.json').write_text(json.dumps(misleading))
        self.record('T1')
        with self.assertRaisesRegex(ops.OpsError,'ROUTING_RECORD_EXISTS'):self.record('T1')

    def test_missing_or_wrong_worktree_code_is_refused(self):
        fake=self.Fake()
        with self.assertRaisesRegex(ops.OpsError,'CODE_PATH_NOT_IN_BASE'):self.record(client=fake,codes=['src/missing.py:1'])
        with self.assertRaisesRegex(ops.OpsError,'INVALID_SOURCE_PATH'):self.record(client=fake,codes=['.worktrees/other/src/search.py:1'])
        self.assertFalse(fake.calls)

    def test_git_show_failure_is_not_new_file(self):
        original=ops.subprocess.run
        def fail_show(argv,*a,**kw):
            if argv[:2]==['git','show']:
                return subprocess.CompletedProcess(argv,1,b'',b'error')
            return original(argv,*a,**kw)
        with patch.object(ops.subprocess,'run',side_effect=fail_show):
            with self.assertRaisesRegex(ops.OpsError,'GIT_CODE_READ_FAILED'):self.record()

    def test_noncanonical_code_and_new_file_paths_are_normalized(self):
        for index, (existing, new) in enumerate((('./src/search.py','./src/new.py'),('src//search.py','src//new.py'))):
            with self.subTest(path=existing):
                fake=self.Fake();tid=f'NORMALIZED-{index}'
                self.assertEqual(self.record(tid,client=fake,codes=[existing+':1'])['status'],'recorded')
                rec=json.loads(next(self.home.glob(f'*-{tid}.json')).read_text())
                self.assertEqual(rec['code_lines'],2)
                self.assertIn('# src/search.py (수정 전)',rec['input'])
                self.assertIn('return 1',fake.calls[0][0]['task'])
                self.assertNotIn('(새 파일)',rec['input'])
            with self.subTest(path=new):
                tid=f'NEW-{index}'
                self.record(tid,codes=[new+':1'],new_files=['src/new.py'])
                rec=json.loads(next(self.home.glob(f'*-{tid}.json')).read_text())
                self.assertEqual(rec['code_lines'],0)
                self.assertIn('# src/new.py (새 파일)',rec['input'])

    def test_noncanonical_existing_file_cannot_be_declared_new(self):
        for alias in ('./src/search.py','src//search.py'):
            for code, new in ((alias,alias),(alias,'src/search.py'),('src/search.py',alias)):
                with self.subTest(code=code,new=new):
                    fake=self.Fake()
                    with self.assertRaisesRegex(ops.OpsError,'DECLARED_NEW_FILE_EXISTS_IN_BASE'):
                        self.record(client=fake,codes=[code+':1'],new_files=[new])
                    self.assertFalse(fake.calls)
        self.assertEqual(list(self.home.glob('*-T1.json')),[])

    def test_empty_plan_after_post_hoc_filter_is_refused(self):
        fake=self.Fake()
        with self.assertRaisesRegex(ops.OpsError,'EMPTY_ROUTING_PLAN'):self.record(plan='docs/jobs/todo/plan.md:3-4',client=fake)
        with self.assertRaisesRegex(ops.OpsError,'EMPTY_ROUTING_PLAN'):self.record(plan='docs/jobs/todo/plan.md:1-1',client=fake)
        self.assertFalse(fake.calls)

    def test_secret_in_record_metadata_and_result_is_refused(self):
        secret='synthetic-routing-secret-123'
        with patch.dict(os.environ,{'TYPESAFE_API_KEY':secret}):
            for field in ('note','reason','summary'):
                with self.subTest(field=field),self.assertRaisesRegex(JevError,'SENSITIVE_CONTENT_BLOCKED'):
                    self.record(**{field:secret})
            self.assertEqual(list(self.home.glob('*-T1.json')),[])
        self.record()
        before=next(self.home.glob('*-T1.json')).read_bytes()
        with patch.dict(os.environ,{'TYPESAFE_API_KEY':secret}):
            with self.assertRaisesRegex(JevError,'SENSITIVE_CONTENT_BLOCKED'):
                ops.route_result(self.root,self.config,'T1','clean',secret)
        self.assertEqual(next(self.home.glob('*-T1.json')).read_bytes(),before)

    def test_secret_in_jev_raw_response_is_refused_before_save(self):
        secret='synthetic-routing-secret-456'
        class SecretFake(self.Fake):
            def system_one(self,state,questions):
                result=super().system_one(state,questions)
                result['unexpected_metadata']=secret
                return result
        with patch.dict(os.environ,{'TYPESAFE_API_KEY':secret}):
            with self.assertRaisesRegex(JevError,'SENSITIVE_CONTENT_BLOCKED'):self.record(client=SecretFake())
        self.assertEqual(list(self.home.glob('*-T1.json')),[])

    def test_log_failure_can_sync_without_jev_recall(self):
        fake=self.Fake()
        with patch.object(ops,'rewrite_routing_log',side_effect=OSError('injected write failure')):
            with self.assertRaises(OSError):self.record(client=fake)
        self.assertEqual(len(fake.calls),1)
        self.assertEqual(ops.route_sync(self.root,self.config)['status'],'routing_log_synced')
        self.assertIn('| T1 |',self.log.read_text())
        self.assertEqual(len(fake.calls),1)

    def test_log_preflight_blocks_before_jev_and_json(self):
        fake=self.Fake()
        with patch.object(ops,'routing_log_preflight',side_effect=ops.OpsError('ROUTING_LOG_NOT_WRITABLE')):
            with self.assertRaisesRegex(ops.OpsError,'ROUTING_LOG_NOT_WRITABLE'):self.record(client=fake)
        self.assertFalse(fake.calls);self.assertEqual(list(self.home.glob('*-T1.json')),[])

    def test_file_limit_combines_repeated_code_specs(self):
        (self.root/'src/big.py').write_text(''.join(f'x{i} = {i}\n' for i in range(1,601)));self.git('add','.');self.git('commit','-qm','big')
        text, count=ops.routing_code_text(self.root,self.git('rev-parse','HEAD'),['src/big.py:60','./src/big.py:300','src//big.py:500'])
        self.assertEqual(count,93)
        self.assertEqual(text.count('# src/big.py (수정 전)'),1)
        text, count=ops.routing_code_text(self.root,self.git('rev-parse','HEAD'),['./src/big.py:10-150','src//big.py:300-450'])
        self.assertEqual(count,120)


class HardImplementationDispatchTests(RepoFixture):
    """codex_direct: Astra implements only tasks Claude routed to Astra; Astra's work is reviewed by Opus."""
    def setUp(self):
        super().setUp()
        self.config['implementation_routing']={'tiers':{'standard':'gpt-6-sol','moderate':'claude-opus-5-5 (subagent)','hard':'gpt-6-astra'}}
        self.home=cd.state_home(self.root)/'routing';self.home.mkdir(parents=True,exist_ok=True)
    def routed(self,tid,claude):
        (self.home/f'20260924-{tid}.json').write_text(json.dumps({'task_id':tid,'claude':claude}))
    def request(self,**kw):
        p=self.root/'instruction.txt';p.write_text('implement it')
        r={'task_id':'hard-1','role':'hard_implementation','execution':'implementation','workspace':str(self.root),
           'prompt_file':str(p),'approval_reference':'approved','request_mode':'plan-and-implement','implementation_authorized':True}
        r.update(kw);return r
    def test_requires_routing_record(self):
        with self.assertRaisesRegex(cd.DispatchError,'REQUIRES_CLAUDE_ASTRA_ROUTING: routing_task_id missing'):cd.dispatch(self.root,self.request(),self.config)
        with self.assertRaisesRegex(cd.DispatchError,'no routing record'):cd.dispatch(self.root,self.request(routing_task_id='X1'),self.config)
    def test_routing_task_id_requires_exact_filename_and_json(self):
        self.routed('PREFIX-X1','astra')
        with self.assertRaisesRegex(cd.DispatchError,'no routing record'):cd.require_claude_astra_routing(self.root,'X1')
        (self.home/'20260924-X1.json').write_text(json.dumps({'task_id':'OTHER','claude':'astra'}))
        with self.assertRaisesRegex(cd.DispatchError,'no routing record'):cd.require_claude_astra_routing(self.root,'X1')
    def test_refuses_when_claude_chose_another_tier(self):
        self.routed('X1','opus')
        with self.assertRaisesRegex(cd.DispatchError,'did not route it to Astra'):cd.dispatch(self.root,self.request(routing_task_id='X1'),self.config)
    def test_routed_task_passes_gate_and_uses_astra_model(self):
        self.routed('X1','astra')
        # The gate passes; the fixture's primary checkout then fails the linked-worktree rule, after role/model checks.
        with self.assertRaisesRegex(cd.DispatchError,'LINKED_WORKTREE_REQUIRED'):cd.dispatch(self.root,self.request(routing_task_id='X1'),self.config)
        with self.assertRaisesRegex(cd.DispatchError,'ROLE_MODEL_CONFLICT|LINKED_WORKTREE'):cd.dispatch(self.root,self.request(routing_task_id='X1',model='gpt-6-sol'),self.config)
    def test_hard_role_needs_implementation_execution(self):
        self.routed('X1','astra')
        with self.assertRaisesRegex(cd.DispatchError,'IMPLEMENTER_EXECUTION_MISMATCH'):cd.dispatch(self.root,self.request(routing_task_id='X1',execution='research'),self.config)
    def test_missing_routing_config_refused(self):
        del self.config['implementation_routing'];self.routed('X1','astra')
        with self.assertRaisesRegex(cd.DispatchError,'MISSING_IMPLEMENTATION_ROUTING_CONFIG'):cd.dispatch(self.root,self.request(routing_task_id='X1'),self.config)
    def test_astra_work_not_reviewed_by_astra(self):
        r=self.request(role='review',execution='research',implemented_by='gpt-6-astra',implementation_authorized=False,request_mode='plan-only')
        with self.assertRaisesRegex(cd.DispatchError,'ASTRA_IMPLEMENTATION_REVIEWED_BY_OPUS'):cd.dispatch(self.root,r,self.config)
    def test_sol_path_unchanged(self):
        r=self.request(role='implementation',implementation_authorized=False)
        with self.assertRaisesRegex(cd.DispatchError,'NOT_AUTHORIZED'):cd.dispatch(self.root,r,self.config)

class SourcePathGuard(unittest.TestCase):
    def test_env_example_template_is_allowed_but_env_files_stay_blocked(self):
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            root=Path(d); (root/".env.example").write_text("KEY=\n"); (root/".env").write_text("KEY=x\n")
            self.assertEqual(ops.source_path(root, ".env.example"), root/".env.example")
            for bad in (".env", ".env.local", "apps/.env.production", ".envrc"):
                with self.assertRaises(ops.OpsError):
                    ops.source_path(root, bad)
