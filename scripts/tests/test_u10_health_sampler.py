import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread

ROOT = Path(__file__).resolve().parents[2]
def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module

sampler = load("sampler", ROOT / "scripts/u10-health-sampler.py")
runner = load("runner", ROOT / "scripts/u10-prep.py")


def metrics(attempts=10, success=8, failed=1, uptime=10, generation="11111111-1111-1111-1111-111111111111"):
    values = {"generation_info{generation=\"" + generation + "\"}": 1,
              "uptime_seconds": uptime, "attempts_total": attempts, "inflight": attempts-success-failed,
              "unbounded_attempts_total": 0}
    values.update({'results_total{result="' + name + '"}': success if name == "success" else failed if name == "http_failure" else 0 for name in sampler.RESULTS})
    return "\n".join(sampler.PREFIX + k + " " + str(v) for k, v in values.items())


class HealthSamplerTests(unittest.TestCase):
    def test_recovered_reset_sample_keeps_history_without_application_alarm(self):
        status = dict(run_id='recovered-run', artifact_sha256='a'*64, coordinate_count=1,
                      settled_count=1, unsettled_count=0, unsettled=[], unsettled_omitted=False,
                      applying=False, inspection_result={'inspection':'complete'},
                      application_result={'application':'failed','error':'GenerationBusy: parser occupied'})
        original = json.dumps(status, sort_keys=True)
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            document = dict(family='period-reset', coordinates=[dict(coordinate='candle-store/krx/W/005930.csv', start='20250106', target='20261005')])
            batch = dict(run_id=status['run_id'], artifact_sha256=status['artifact_sha256'], coordinates=[document['coordinates'][0]['coordinate']])
            (folder/'input.json').write_text(json.dumps(document))
            (folder/'state.json').write_text(json.dumps(dict(batches=[batch])))
            class Fake:
                def get(self, path, deadline, authenticated=False):
                    if path == '/metrics': return metrics(15,14,1,15)
                    if path.startswith('/api/market-calendar?'):
                        return json.dumps(dict(state='confirmed_closed', target_period_closed=True))
                    return json.dumps(status)
            sample, _ = sampler.observe(Fake(), sampler.parse_metrics(metrics(10,9,1,10)), folder/'input.json', folder/'state.json')
            self.assertEqual(sample['alarm'], [])
            self.assertEqual(sample['runs'][0]['historical_application_result'], status['application_result'])
            self.assertEqual(json.dumps(status, sort_keys=True), original)
            sampler.save(folder/'health.json', sample)
            runner.health(folder/'health.json', folder, 1, 10, 0)

    def test_recovered_reset_boundaries_match_both_consumers(self):
        status = dict(run_id='recovered-run', artifact_sha256='a'*64, coordinate_count=1,
                      settled_count=1, unsettled_count=0, unsettled=[], unsettled_omitted=False,
                      applying=False, inspection_result={'inspection':'complete'},
                      application_result={'application':'failed','error':'GenerationBusy: parser occupied'})
        batch = dict(run_id='recovered-run', artifact_sha256='a'*64, coordinates=['candle-store/krx/W/005930.csv'])
        cases = [
            ('zero', {'coordinate_count':0,'settled_count':0,'application_result':{'application':'complete'}}, {'coordinates':[]}),
            ('partial', {'settled_count':0}, {}),
            ('count', {'coordinate_count':2}, {}),
            ('unsettled', {'unsettled_count':1}, {}),
            ('applying', {'applying':True}, {}),
            ('identity', {'run_id':'different'}, {}),
            ('artifact', {'artifact_sha256':'b'*64}, {}),
            ('unpinned', {}, {'artifact_sha256':None}),
            ('missing_evidence', {'settled_count':None}, {}),
            ('hidden_pending', {'unsettled_omitted':True}, {}),
            ('pending_list', {'unsettled':[{'stage':'Intent'}]}, {}),
            ('inspection', {'inspection_result':{'inspection':'failed'}}, {}),
            ('invalid_count', {'settled_count':True}, {}),
        ]
        with tempfile.TemporaryDirectory() as folder:
            execution = runner.Runner(Path(folder)/'state.json', dict(family='period-reset', batches=[batch]), None, lambda:None)
            for name, change, batch_change in cases:
                with self.subTest(name=name):
                    observed, expected = status | change, batch | batch_change
                    with self.assertRaises(runner.Stop): execution.verify_settlement(expected.copy(), observed)
                    self.assertTrue(sampler.run_alarms(observed, expected, 'period-reset'))
            execution.family = 'reimport'
            with self.assertRaises(runner.Stop): execution.verify_settlement(batch.copy(), status | {'applied_count':1})
            self.assertIn('application_failed', sampler.run_alarms(status | {'failed_count':0}, batch, 'reimport'))

    def test_send_deltas_and_fail_closed_boundaries(self):
        before = sampler.parse_metrics(metrics())
        after = sampler.parse_metrics(metrics(15, 11, 2, 15))
        result = sampler.flow(before, after)
        self.assertEqual((result["rps"], result["error_rate"], after["inflight"]), (1, .25, 2))
        for key, value in (("generation", "new"), ("attempts_total", 9), ("success", 7), ("uptime", 10), ("unbounded_attempts_total", 1)):
            with self.subTest(key=key), self.assertRaises(sampler.Unavailable):
                sampler.flow(before, dict(after, **{key:value}))
        with self.assertRaises(sampler.Unavailable):
            sampler.flow(None, after)
        idle = sampler.flow(before, dict(before, uptime=15))
        self.assertEqual((idle["rps"], idle["error_rate"]), (0, -1))
        self.assertFalse(idle["idle_observed"])  # An existing request is still inflight.
        with self.assertRaises(KeyError):
            sampler.parse_metrics(metrics().replace(sampler.PREFIX + "inflight 1", ""))

    def test_observed_idle_starts_and_resumes_without_provider_success(self):
        from scripts.tests.test_u10_prep import server
        with tempfile.TemporaryDirectory() as directory, server() as (base, trace, _):
            folder = Path(directory)
            source, state, health = (folder/n for n in ("input.json", "state.json", "health.json"))
            document = dict(family="reimport", row_exception_approval=dict(approval_file_sha256="b"*64, entry_count=0), coordinates=[dict(
                venue="krx", period="D", code="005930", start="20260102", target="20261013")])
            source.write_text(json.dumps(document))
            state.write_text('{"batches":[{"coordinates":[]}]}')
            class Observer:
                uptime = 15
                def get(self, path, deadline, authenticated=False):
                    return metrics(10, 10, 0, self.uptime) if path == "/metrics" else '{"state":"confirmed_open"}'
            observer = Observer()
            previous = sampler.parse_metrics(metrics(10, 10, 0, 10))
            execution = runner.Runner(folder/"runner.json", runner.plan(document), runner.HTTP(base, None),
                lambda **kw: runner.health(health, folder, 1, 100, 0, **kw), poll=0, action_interval=0)
            for uptime, action in ((15, execution.run), (20, execution.resume)):
                observer.uptime = uptime
                sample, previous = sampler.observe(observer, previous, source, state)
                self.assertIs(sample["idle_observed"], True)
                self.assertEqual((sample["rps"], sample["error_rate"], sample["attempts_delta"],
                                  sample["completed_delta"], sample["counters"]["inflight"]), (0, -1, 0, 0, 0))
                self.assertEqual(sample["alarm"], ["no_completed_requests"])
                sampler.save(health, sample)
                action()
                self.assertEqual(json.loads(health.read_text()), sample)
            self.assertTrue(execution.state["batches"][0]["settled"])
            self.assertIsNone(execution.state["collector_pending"])
            self.assertIs(execution.state["events"][-1]["status"]["paused"], False)
            bindings = [body for _, path, body in trace if path.endswith("/challenges")]
            self.assertEqual(bindings[-1]["operation_class"], "ingestion_collectors_resume")
            self.assertTrue(any(path.endswith("/inspect") for _, path, _ in trace))
            self.assertTrue(any(path.endswith("/collectors/resume") for _, path, _ in trace))

    def test_idle_exception_keeps_observation_and_health_blocks(self):
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            source, state, health = (folder/n for n in ("input.json", "state.json", "health.json"))
            document = dict(family="reimport", coordinates=[dict(
                venue="krx", period="D", code="005930", start="20260102", target="20261013")])
            source.write_text(json.dumps(document))
            state.write_text('{"batches":[{"coordinates":[]}]}')
            class Observer:
                raw = metrics(10, 10, 0, 15)
                def get(self, path, deadline, authenticated=False):
                    return self.raw if path == "/metrics" else '{"state":"confirmed_open"}'
            observer = Observer()
            previous = sampler.parse_metrics(metrics(10, 10, 0, 10))
            idle, _ = sampler.observe(observer, previous, source, state)
            gateway = unittest.mock.Mock()
            execution = runner.Runner(folder/"runner.json", runner.plan(document), gateway,
                lambda: runner.health(health, folder, 1, 1, 0))
            # Each is one required rejection boundary, not a product of variants.
            for baseline, raw in (
                (None, observer.raw),
                (previous, metrics(10, 10, 0, 15, "22222222-2222-2222-2222-222222222222")),
                (previous, observer.raw.replace(sampler.PREFIX + "inflight 0", "")),
                (previous, observer.raw.replace(sampler.PREFIX + "inflight 0", sampler.PREFIX + "inflight 1")),
                (previous, metrics(9, 9, 0, 15)),
                (previous, metrics(10, 10, 0, 10)),
                (previous, observer.raw.replace("unbounded_attempts_total 0", "unbounded_attempts_total 1")),
                (sampler.parse_metrics(metrics()), metrics(uptime=15)),
                (previous, metrics(11, 10, 0, 15)),
                (previous, metrics(11, 10, 1, 15)),
                (previous, metrics(20, 20, 0, 15)),
            ):
                with self.subTest(baseline=baseline, raw=raw):
                    observer.raw = raw
                    sample, _ = sampler.observe(observer, baseline, source, state)
                    self.assertIsNot(sample.get("idle_observed"), True)
                    sampler.save(health, sample)
                    with self.assertRaises(runner.Stop): execution.resume()
            for change in (
                dict(idle_observed=False),  # rps=0/error_rate=-1 alone is insufficient.
                dict(observed_unix=time.time()-61),
                dict(observed_unix=time.time()+60),
                dict(alarm=["no_completed_requests", "artifact_changed"]),
            ):
                with self.subTest(change=change):
                    sampler.save(health, idle | change)
                    with self.assertRaises(runner.Stop): execution.resume()
            sampler.save(health, idle)
            with self.assertRaisesRegex(runner.Stop, "disk reserve exhausted"):
                runner.health(health, folder, 10**30, 1, 0)
            gateway.request.assert_not_called()

    def test_get_observation_alarm_and_outage_recovery(self):
        with tempfile.TemporaryDirectory() as folder:
            input_path, state_path = Path(folder)/"input.json", Path(folder)/"state.json"
            coordinate = dict(venue="krx", period="D", code="005930", start="20260102", target="20261013")
            input_path.write_text(json.dumps(dict(family="reimport", coordinates=[coordinate])))
            batch = dict(run_id="fixture", coordinates=[coordinate], artifact_sha256="a"*64)
            state_path.write_text(json.dumps(dict(batches=[batch])))
            class Fake:
                raw = metrics()
                failed = False
                def get(self, path, deadline, authenticated=False):
                    if self.failed:
                        raise sampler.Unavailable("get_transport_failed")
                    if path == "/metrics": return self.raw
                    if path.startswith("/api/market-calendar?"):
                        return '{"state":"confirmed_open"}'
                    self_case.assertTrue(authenticated)
                    return json.dumps(dict(run_id="fixture", coordinate_count=1, unsettled_count=1,
                                           failed_count=0, artifact_sha256="b"*64))
            self_case, http = self, Fake()
            sample, previous = sampler.observe(http, None, input_path, state_path)
            self.assertTrue(sample["calendars"][0]["confirmed"])
            self.assertIn("artifact_changed", sample["alarm"])
            self.assertIn("unsettled_count", sample["alarm"])
            http.failed = True
            sample, previous = sampler.observe(http, previous, input_path, state_path)
            self.assertEqual(sample["rps"], -1)
            self.assertIsNone(previous)
            http.failed = False
            sample, previous = sampler.observe(http, previous, input_path, state_path)
            self.assertIn("baseline_required", sample["alarm"])
            http.raw = metrics(15, 13, 1, 15)
            sample, previous = sampler.observe(http, previous, input_path, state_path)
            self.assertEqual((sample["rps"], sample["error_rate"]), (1, 0))
            self.assertTrue(sample["calendar_ready"])
            health_path = Path(folder)/"health.json"
            sampler.save(health_path, sample)
            with self.assertRaises(runner.Stop):
                runner.health(health_path, folder, 1, 100, 1)
            reset = dict(family="period-reset", coordinates=["candle-store/krx/W/005930.csv"])
            self.assertEqual(sampler.calendar_targets(reset), [])
            reset["target"] = "20261013"
            self.assertEqual(sampler.calendar_targets(reset), [("krx", "20261013", "W")])
            self.assertIn("application_failed", sampler.run_alarms(dict(run_id="fixture", coordinate_count=1,
                unsettled_count=0, artifact_sha256="a"*64, application_result={"application":"interrupted"}), batch, "period-reset"))

    def test_target_calendar_and_healthy_runner_gate(self):
        # 2026-10-14 00:00 KST: still 2026-10-13 in UTC.
        now = sampler.dt.datetime(2026, 10, 13, 15, tzinfo=sampler.dt.timezone.utc).timestamp()
        with tempfile.TemporaryDirectory() as folder, patch.object(sampler.time, "time", return_value=now):
            input_path, state_path, health_path = (Path(folder)/n for n in ("input.json", "state.json", "health.json"))
            class Fake:
                calendar_state = "confirmed_open"
                period_closed = True
                paths = []
                def get(self, path, deadline, authenticated=False):
                    self.paths.append(path)
                    if path == "/metrics": return metrics(15, 13, 1, 15)
                    if path.startswith("/api/market-calendar?"):
                        return json.dumps(dict(state=self.calendar_state, target_period_closed=self.period_closed))
                    return json.dumps(dict(run_id="fixture", coordinate_count=1, unsettled_count=0,
                                           failed_count=0, artifact_sha256="a"*64))
            http = Fake()
            previous = sampler.parse_metrics(metrics())
            for family, venue, date, state, ready in (
                ("reimport", "krx", "20261013", "confirmed_open", True),
                ("reimport", "nxt", "20261013", "confirmed_open", True),
                ("reimport", "index/krx", "20261013", "confirmed_open", True),
                ("period-reset", "unified", "20261005", "confirmed_open", True),
                ("period-reset", "index/krx", "20261005", "confirmed_open", True),
                ("reimport", "krx", "20261014", "confirmed_open", False),
                ("reimport", "krx", "20261015", "confirmed_open", False),
                ("reimport", "krx", "20261013", "confirmed_closed", False),
                ("reimport", "krx", "20261013", "unverified", False),
            ):
                with self.subTest(family=family, venue=venue, date=date, state=state):
                    coordinate = dict(venue=venue, period="D", target=date) if family == "reimport" else dict(
                        coordinate=f"candle-store/{venue}/W/005930.csv", start="20250106", target=date)
                    input_path.write_text(json.dumps(dict(family=family, coordinates=[coordinate])))
                    batch = dict(run_id="fixture", coordinates=[coordinate], artifact_sha256="a"*64)
                    state_path.write_text(json.dumps(dict(batches=[batch])))
                    http.calendar_state, http.paths = state, []
                    sample, _ = sampler.observe(http, previous, input_path, state_path)
                    self.assertEqual(sample["calendar_ready"], ready)
                    self.assertEqual({c["venue"] for c in sample["calendars"]}, {"krx", "nxt"} if venue == "unified" else {"krx" if venue == "index/krx" else venue})
                    sampler.save(health_path, sample)
                    self.assertEqual(sample["alarm"], [])
                    self.assertEqual(bool(sample["calendar_diagnostics"]), not ready)
                    self.assertTrue(runner.health(health_path, folder, 1, 100, 1))
            # A planned batch must allow the first inspect, before any run exists.
            http.calendar_state = "confirmed_open"
            state_path.write_text(json.dumps(dict(batches=[dict(coordinates=[coordinate])])))
            sample, _ = sampler.observe(http, previous, input_path, state_path)
            self.assertEqual(sample["runs"], [])
            self.assertEqual(sample["alarm"], [])
            sampler.save(health_path, sample)
            runner.health(health_path, folder, 1, 100, 1)

            # F1: use the same closed/forming W/M/Y labels as DATEPIN's Rust test.
            for period, start, closed, forming in (
                ("W", "20250106", "20261005", "20261012"),
                ("M", "20250101", "20260901", "20261001"),
                ("Y", "20250101", "20250101", "20260101"),
            ):
                for date, ready in ((closed, True), (forming, False)):
                    with self.subTest(period=period, target=date):
                        coordinate = dict(coordinate=f"candle-store/krx/{period}/005930.csv", start=start, target=date)
                        document = dict(family="period-reset", coordinates=[coordinate])
                        input_path.write_text(json.dumps(document))
                        state_path.write_text(json.dumps(runner.plan(document)))
                        http.period_closed, http.paths = ready, []
                        sample, _ = sampler.observe(http, previous, input_path, state_path)
                        self.assertEqual(sample["calendar_ready"], ready)
                        self.assertTrue(any("timeframe=" + period in path for path in http.paths))
                        self.assertEqual(sample["calendar_diagnostics"], [] if ready else ["calendar_target_not_closed"])
                        sampler.save(health_path, sample)
                        self.assertEqual(sample["alarm"], [])
                        self.assertTrue(runner.health(health_path, folder, 1, 100, 1))

    def test_period_holiday_label_uses_server_closure(self):
        with tempfile.TemporaryDirectory() as folder:
            input_path, state_path, health_path = (Path(folder)/n for n in ("input.json", "state.json", "health.json"))
            input_path.write_text(json.dumps(dict(family="period-reset", coordinates=[dict(
                coordinate="candle-store/krx/W/005930.csv", start="20250106", target="20261005")])))
            state_path.write_text(json.dumps(dict(batches=[dict(coordinates=[])])))
            previous = sampler.parse_metrics(metrics())
            class Fake:
                calendar = {}
                def get(self, path, deadline, authenticated=False):
                    if path == "/metrics":
                        return metrics(15, 13, 1, 15)
                    self_case.assertEqual(path, "/api/market-calendar?market=kr&venue=krx&date=20261005&timeframe=W")
                    return json.dumps(self.calendar)
            self_case, http = self, Fake()
            for calendar, ready in (
                (dict(state="confirmed_closed", target_period_closed=True), True),
                (dict(state="confirmed_closed", target_period_closed=False), False),
                (dict(state="confirmed_closed"), False),
                (dict(state="rule_projected_closed", target_period_closed=False), False),
                (dict(state="unverified", target_period_closed=False), False),
            ):
                with self.subTest(calendar=calendar):
                    http.calendar = calendar
                    sample, _ = sampler.observe(http, previous, input_path, state_path)
                    self.assertEqual(sample["calendar_ready"], ready)
                    self.assertFalse(sample["calendars"][0]["confirmed"])
                    self.assertEqual(sample["calendar_diagnostics"], [] if ready else ["calendar_target_not_closed"])
                    sampler.save(health_path, sample)
                    self.assertEqual(sample["alarm"], [])
                    self.assertTrue(runner.health(health_path, folder, 1, 100, 1))

    def test_foreground_get_only_atomic_output_and_stop(self):
        methods = []
        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args): pass
            def do_GET(self):
                methods.append(("GET", self.path))
                body = metrics() if self.path == "/metrics" else '{"state":"confirmed_open"}'
                self.send_response(200)
                self.end_headers()
                self.wfile.write(body.encode())
            def do_POST(self):
                methods.append(("POST", self.path))
                self.send_error(405)
        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            with tempfile.TemporaryDirectory() as folder:
                folder = Path(folder)
                input_path, state_path, output = (folder/n for n in ("input.json", "state.json", "health.json"))
                input_path.write_text(json.dumps(dict(family="reimport", coordinates=[dict(venue="krx", target="20261013")])))
                state_path.write_text('{"batches":[{"coordinates":[]}]}')
                proc = subprocess.Popen([sys.executable, "-B", str(ROOT/"scripts/u10-health-sampler.py"),
                    "--gateway", "http://127.0.0.1:"+str(server.server_port), "--input", str(input_path),
                    "--state", str(state_path), "--health-file", str(output)], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
                try:
                    deadline = time.monotonic()+10
                    while time.monotonic() < deadline:
                        if output.exists() and "counters" in json.loads(output.read_text()): break
                        time.sleep(.02)
                    self.assertIn("counters", json.loads(output.read_text()))
                    proc.terminate()
                    stdout, stderr = proc.communicate(timeout=5)
                    self.assertEqual(proc.returncode, 0, stderr)
                    self.assertEqual(json.loads(output.read_text())["alarm"], ["sampler_stopped"])
                finally:
                    if proc.poll() is None:
                        proc.kill()
                        proc.communicate()
                self.assertTrue(any(path == "/metrics" for _, path in methods))
                self.assertTrue(any(path.startswith("/api/market-calendar?") for _, path in methods))
                self.assertTrue(all(method == "GET" for method, _ in methods))
        finally:
            server.shutdown()
            thread.join()
            server.server_close()


    def test_calendar_failures_are_diagnostic_and_never_hide_run_or_flow_failures(self):
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            source, state, health = (folder/name for name in ('input.json','state.json','health.json'))
            coordinate = dict(venue='krx',period='D',code='005930',start='20260102',target='20261013')
            source.write_text(json.dumps(dict(family='reimport',coordinates=[coordinate])))
            state.write_text(json.dumps(dict(batches=[dict(run_id='fixture',coordinates=[coordinate],artifact_sha256='a'*64)])))
            class Observer:
                calendar_error = False
                corrupt = False
                calls = []
                def get(self,path,deadline,authenticated=False):
                    self.calls.append(path)
                    if path == '/metrics': return metrics(15,15,0,15)
                    if path.startswith('/api/market-calendar?'):
                        if self.calendar_error: raise sampler.ObservationUnavailable('timeout',timeout=True,elapsed_seconds=1)
                        return json.dumps(dict(state='unverified'))
                    return json.dumps(dict(run_id='fixture',coordinate_count=1,unsettled_count=0,failed_count=0,
                        artifact_sha256=('b' if self.corrupt else 'a')*64))
            observer=Observer()
            previous=sampler.parse_metrics(metrics(10,10,0,10))
            for error in (False,True):
                observer.calendar_error=error;observer.corrupt=False;observer.calls=[]
                sample,_=sampler.observe(observer,previous,source,state)
                self.assertFalse(sample['calendar_ready'])
                self.assertTrue(sample['calendar_diagnostics'])
                self.assertIn('/api/system/ops/candle-ingestion/reimport/fixture',observer.calls)
                sampler.save(health,sample);before=health.read_bytes()
                self.assertTrue(runner.health(health,folder,1,2,0))
                self.assertEqual(health.read_bytes(),before)
                for change in (dict(observed_unix=time.time()-61),dict(rps=5),dict(error_rate=.5)):
                    sampler.save(health,sample|change)
                    with self.assertRaises(runner.Stop): runner.health(health,folder,1,2,0)
                observer.corrupt=True
                broken,_=sampler.observe(observer,previous,source,state)
                self.assertIn('artifact_changed',broken['alarm'])
                sampler.save(health,broken)
                with self.assertRaises(runner.Stop): runner.health(health,folder,1,2,0)


if __name__ == "__main__":
    unittest.main()
