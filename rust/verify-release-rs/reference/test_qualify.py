"""Hermetic controller checks; these establish no Rust or Go parity."""
import importlib.util
import copy
import http.client
import io
import json
from pathlib import Path
import struct
import sys
import threading
import tarfile
import tempfile
import unittest
import urllib.request
import urllib.parse
import zipfile
from unittest import mock

spec = importlib.util.spec_from_file_location("qualify", Path(__file__).with_name("qualify.py"))
qualify = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qualify)


def invoke_python_script(command, *args, **kwargs):
    """Run real script fixtures through Python on every supported host."""
    return qualify.invoke([sys.executable, "-B", *command], *args, **kwargs)


class FixtureContracts(unittest.TestCase):
    def test_refusal_fixture_closes_listener_and_retains_connections(self):
        source = (
            "import errno,json,socket,sys,urllib.parse\n"
            "case=json.loads(sys.stdin.readline())\n"
            "url=urllib.parse.urlsplit(case['endpoint'])\n"
            "try:\n"
            " with socket.create_connection((url.hostname,url.port),timeout=3):\n"
            "  refused=False\n"
            "except ConnectionRefusedError:\n"
            " refused=True\n"
            "print(json.dumps({'error':'','stdout':'','value':{'refused':refused}}),flush=True)\n"
        )
        case = {"id": "refused-setup", "network_route": "refused",
                "input": {"endpoint": "<refused>"}}
        observed = qualify.invoke([sys.executable, "-B", "-c", source], [case])
        self.assertEqual(observed[0]["reply"]["value"], {"refused": True})
        self.assertEqual(observed[0]["requests"], [])

    def test_recording_environment_applies_to_every_case_without_mutating_capture(self):
        command = [sys.executable, "-B", "-u", "-c", "import sys,json,os\nfor line in sys.stdin:\n json.loads(line);print(json.dumps({'error':'','stdout':'','value':{'root':os.environ.get('GOROOT'),'tz':os.environ.get('TZ')}}),flush=True)"]
        environment = dict(qualify.os.environ, GOROOT="/captured-reference-root", TZ="UTC")
        captured = environment.copy()
        corpus = [{"id": name, "input": {"op": "unused"}} for name in ("first", "second")]
        observed = qualify.invoke(command, corpus, base_environment=environment)
        self.assertEqual([row["reply"]["value"] for row in observed],
                         [{"root": "/captured-reference-root", "tz": "UTC"}] * 2)
        self.assertEqual(environment, captured)

    def test_case_environment_overrides_capture_and_expands_fixture_addresses(self):
        command = [sys.executable, "-B", "-u", "-c", "import sys,json,os\nfor line in sys.stdin:\n json.loads(line);print(json.dumps({'error':'','stdout':'','value':{'root':os.environ.get('GOROOT'),'tz':os.environ.get('TZ'),'endpoint':os.environ.get('VERIFIER_TEST_ENDPOINT')}}),flush=True)"]
        environment = dict(qualify.os.environ, GOROOT="/captured-reference-root", TZ="UTC")
        case = {"id": "isolated", "input": {"op": "unused"},
                "environment": {"TZ": "America/Los_Angeles", "VERIFIER_TEST_ENDPOINT": "<api>"}}
        observed = qualify.invoke(command, [case], base_environment=environment)
        value = observed[0]["reply"]["value"]
        self.assertEqual(value["root"], "/captured-reference-root")
        self.assertEqual(value["tz"], "America/Los_Angeles")
        self.assertRegex(value["endpoint"], r"^http://127\.0\.0\.1:[0-9]+$")
        self.assertEqual(environment["TZ"], "UTC")
        self.assertNotIn("VERIFIER_TEST_ENDPOINT", environment)

    def test_case_environment_requires_a_fresh_process_even_without_capture(self):
        corpus = [{"id": "first", "input": {}, "environment": {"TZ": "UTC"}},
                  {"id": "second", "input": {}}]
        with mock.patch.object(qualify.subprocess, "Popen") as start:
            with self.assertRaisesRegex(ValueError, "one fresh process per case"):
                qualify.invoke([sys.executable], corpus)
        start.assert_not_called()

    def test_reference_capture_precedes_build_and_pins_returned_environment(self):
        calls = []
        identity = {"synthetic": "capture plumbing only"}
        def capture(command, environment):
            self.assertEqual(environment["GOTOOLCHAIN"], "local")
            calls.append("capture")
            environment["GOROOT"] = "/captured-reference-root"
            return identity
        def command(run, name, argv, **options):
            self.assertEqual(calls[0], "capture")
            self.assertEqual(run.env["GOROOT"], "/captured-reference-root")
            calls.append(name)
            if name == "build-go-reference":
                Path(argv[argv.index("-o") + 1]).write_bytes(b"synthetic executable identity")
            return b"synthetic tool receipt\n"
        with tempfile.TemporaryDirectory(prefix="verifier-build-capture-test-") as temporary:
            directory = Path(temporary)
            with mock.patch.object(qualify.HISTORY, "capture", side_effect=capture), mock.patch.object(
                    qualify.NATIVE.Run, "command", command):
                build = qualify.build_go(directory)
            self.assertEqual(calls, ["capture", "build-go-reference", "go-reference-version", "go-reference-build-info"])
            self.assertEqual(build["receipt"]["timezone_build"], identity)
            self.assertEqual(set(build["receipt"]["sources"]), {
                "scripts/verify-release/main.go", "scripts/verify-release/native.go",
                "rust/verify-release-rs/reference/adapter.go.txt"})
            self.assertEqual(build["environment"]["GOROOT"], "/captured-reference-root")
            self.assertEqual(json.loads((directory / "build-evidence/timezone-build.json").read_text()), identity)

    def test_failed_reference_identity_prevents_building_or_copying_source(self):
        with tempfile.TemporaryDirectory(prefix="verifier-build-capture-reject-test-") as temporary:
            directory = Path(temporary)
            with mock.patch.object(qualify.HISTORY, "capture", side_effect=ValueError("wrong reference")), mock.patch.object(
                    qualify.NATIVE.Run, "command") as command:
                with self.assertRaisesRegex(ValueError, "wrong reference"):
                    qualify.build_go(directory)
            command.assert_not_called()
            self.assertFalse((directory / "main.go").exists())

    def test_only_demonstrated_missing_inventory_allows_error_line_permutation(self):
        case = copy.deepcopy(qualify.unordered_fixture())
        messages = ["missing asset checksums.txt"] + [
            f"missing asset demo{version}_{os_name}_{arch}.tar.gz"
            for version in ("", "_" + qualify.VERSION)
            for os_name in ("linux", "darwin") for arch in ("amd64", "arm64")]
        first = {"id": case["id"], "reply": {"error": "\n".join(messages), "stdout": "", "value": None}, "requests": []}
        other = copy.deepcopy(first)
        other["reply"]["error"] = "\n".join(reversed(messages))
        self.assertTrue(qualify.equivalent(case, first, other))
        self.assertNotEqual(first, other)
        for error in ["\n".join(messages[:-1]), "\n".join(messages + [messages[0]]),
                      "\n".join(messages).replace("missing asset", "missing  asset", 1),
                      "\n".join(messages) + "\n", "\r\n".join(messages)]:
            bad = copy.deepcopy(other)
            bad["reply"]["error"] = error
            self.assertFalse(qualify.equivalent(case, first, bad))
        for field, value in [("stdout", "ok\n"), ("value", 1), ("status", 0)]:
            bad = copy.deepcopy(other)
            bad["reply"][field] = value
            self.assertFalse(qualify.equivalent(case, first, bad))
        bad = copy.deepcopy(other)
        bad["requests"] = [{"path": "/unexpected"}]
        self.assertFalse(qualify.equivalent(case, first, bad))
        for changed in [dict(case, id="different"), dict(case, ordering_probe=False),
                        dict(case, input=dict(case["input"], version="2.0.0"))]:
            self.assertFalse(qualify.equivalent(changed, first, other))

    def test_corpus_is_unique_and_complete(self):
        corpus = qualify.cases()
        self.assertEqual(len({case["id"] for case in corpus}), len(corpus))
        self.assertGreater(len(corpus), 180)
        self.assertTrue(all("input" in case for case in corpus))
        self.assertTrue(any(case.get("ordering_probe") for case in corpus))
        self.assertEqual(qualify.cases(), corpus)

    def test_review_boundaries_are_separate_frozen_raw_inputs(self):
        module = qualify.review_module()
        corpus = module.cases(vars(qualify))
        self.assertEqual(len(corpus), 82)
        self.assertEqual(len({case["id"] for case in corpus}), 82)
        self.assertFalse({case["id"] for case in corpus} & {case["id"] for case in qualify.cases()})
        cases = {case["id"]: case for case in corpus}
        self.assertEqual(qualify.base64.b64decode(cases["review-token-3"]["input"]["raw_token"]), b"raw\xff \t")
        raw = next(route["body"] for route in cases["review-json-raw-string"]["routes"].values() if "body" in route)
        self.assertIn(b"\xff\xe2\x82", qualify.base64.b64decode(raw))
        corpus[0]["input"]["unexpected"] = "mutation"
        self.assertNotEqual(module.cases(vars(qualify)), corpus)

    def test_yaml_review_is_an_immutable_separate_25_input_cohort(self):
        module = qualify.yaml_module()
        corpus = module.review_cases()
        self.assertEqual(len(corpus), 25)
        self.assertEqual(len({row["id"] for row in corpus}), 25)
        self.assertEqual(qualify.sha(module.REVIEW_INPUTS), module.REVIEW_INPUT_SHA256)
        other = (qualify.cases() + qualify.review_module().cases(vars(qualify))
                 + module.cases() + qualify.review_module().network_cases(vars(qualify))
                 + qualify.gzip_module().cases() + qualify.gzip_module().window_cases())
        self.assertFalse({row["id"] for row in corpus} & {row["id"] for row in other})
        corpus[0]["input"]["data"] = "AA=="
        self.assertNotEqual(module.review_cases(), corpus)
        with tempfile.TemporaryDirectory(prefix="verifier-yaml-input-pin-test-") as temporary:
            changed = Path(temporary) / "inputs.jsonl"
            changed.write_bytes(module.REVIEW_INPUTS.read_bytes() + b"\n")
            with mock.patch.object(module, "REVIEW_INPUTS", changed):
                with self.assertRaisesRegex(RuntimeError, "input bytes differ"):
                    module.review_cases()

    def test_yaml_numeric_probes_are_immutable_disjoint_inputs_without_expected_replies(self):
        module = qualify.yaml_module()
        corpus = module.numeric_cases()
        self.assertEqual(len(corpus), 28)
        self.assertEqual(len({row["id"] for row in corpus}), 28)
        self.assertEqual(qualify.sha(module.NUMERIC_INPUTS), module.NUMERIC_INPUT_SHA256)
        other = (qualify.cases() + qualify.review_module().cases(vars(qualify))
                 + module.cases() + module.review_cases() + qualify.review_module().network_cases(vars(qualify))
                 + qualify.gzip_module().cases() + qualify.gzip_module().window_cases())
        self.assertFalse({row["id"] for row in corpus} & {row["id"] for row in other})
        self.assertTrue(all(set(row) == {"id", "input"} and set(row["input"]) == {"op", "data"}
                            for row in corpus))
        with tempfile.TemporaryDirectory(prefix="verifier-yaml-numeric-pin-test-") as temporary:
            changed = Path(temporary) / "inputs.jsonl"
            changed.write_bytes(module.NUMERIC_INPUTS.read_bytes() + b"\n")
            with mock.patch.object(module, "NUMERIC_INPUTS", changed):
                with self.assertRaisesRegex(RuntimeError, "input bytes differ"):
                    module.numeric_cases()

    def test_yaml_review_records_real_python_transport_twice_without_source_expectations(self):
        """Actual Python replies prove capture plumbing, never Go/Rust behavior."""
        module = qualify.yaml_module()
        source = (f"#!{sys.executable}\nimport json,os,sys\nfor line in sys.stdin:\n"
                  " value=json.loads(line);print(json.dumps({'error':'first\\nsecond','stdout':'',"
                  "'value':{'data':value['data'],'tz':os.environ['TZ']}}),flush=True)\n")
        with tempfile.TemporaryDirectory(prefix="verifier-yaml-record-test-") as temporary:
            root = Path(temporary)
            program = root / "transport.py"
            program.write_text(source)
            program.chmod(0o700)
            build = {"binary": str(program), "receipt": {"synthetic": "Python capture plumbing only"},
                     "environment": dict(qualify.os.environ, TZ="UTC")}
            directory = root / "replay"
            capture = dict(vars(qualify), invoke=invoke_python_script)
            summary = module.record(directory, build, [str(program)], capture, review=True)
            self.assertEqual(summary, {"cases": 25, "differences": [], "unstable_originals": [], "ordering_waivers": []})
            self.assertEqual((directory / "inputs.jsonl").read_bytes(), module.REVIEW_INPUTS.read_bytes())
            original = (directory / "original-1.jsonl").read_bytes()
            self.assertEqual(original, (directory / "original-2.jsonl").read_bytes())
            self.assertEqual(original, (directory / "candidate.jsonl").read_bytes())
            observed = [json.loads(line) for line in original.decode().split("\n") if line]
            self.assertEqual([row["id"] for row in observed], [row["id"] for row in module.review_cases()])
            self.assertEqual([row["reply"]["value"] for row in observed],
                             [{"data": row["input"]["data"], "tz": "UTC"} for row in module.review_cases()])
            proof = json.loads((directory / "provenance.json").read_text())
            self.assertEqual(proof["go"], build["receipt"])
            self.assertEqual(proof["candidate_sha256"], qualify.sha(program))
            self.assertEqual(proof["qualify_sha256"], qualify.sha(Path(qualify.__file__)))
            self.assertEqual(proof["generator_sha256"], qualify.sha(Path(module.__file__)))
            self.assertEqual(proof["inputs_sha256"], module.REVIEW_INPUT_SHA256)
            for name in ("original-1", "original-2", "candidate"):
                receipt = json.loads((directory / (name + "-transport") / "transport.json").read_text())
                self.assertEqual(receipt["argv"], [sys.executable, "-B", str(program)])
                self.assertEqual(receipt["observations"], 25)
                self.assertEqual(receipt["exit"], 0)
                self.assertEqual(receipt["cleanup_errors"], [])

            numeric = root / "numeric-replay"
            summary = module.record(numeric, build, [str(program)], capture, numeric=True)
            self.assertEqual(summary, {"cases": 28, "differences": [], "unstable_originals": [], "ordering_waivers": []})
            self.assertEqual((numeric / "inputs.jsonl").read_bytes(), module.NUMERIC_INPUTS.read_bytes())
            original = (numeric / "original-1.jsonl").read_bytes()
            self.assertEqual(original, (numeric / "original-2.jsonl").read_bytes())
            self.assertEqual(original, (numeric / "candidate.jsonl").read_bytes())
            observed = [json.loads(line) for line in original.decode().split("\n") if line]
            self.assertEqual([row["id"] for row in observed], [row["id"] for row in module.numeric_cases()])
            self.assertEqual([row["reply"]["value"] for row in observed],
                             [{"data": row["input"]["data"], "tz": "UTC"} for row in module.numeric_cases()])
            proof = json.loads((numeric / "provenance.json").read_text())
            self.assertEqual(proof["go"], build["receipt"])
            self.assertEqual(proof["candidate_sha256"], qualify.sha(program))
            self.assertEqual(proof["qualify_sha256"], qualify.sha(Path(qualify.__file__)))
            self.assertEqual(proof["inputs_sha256"], module.NUMERIC_INPUT_SHA256)

    def test_yaml_review_preserves_real_failed_transport_and_partial_output(self):
        """No recovery can convert an actual process failure into an original."""
        module = qualify.yaml_module()
        with tempfile.TemporaryDirectory(prefix="verifier-yaml-failure-test-") as temporary:
            root = Path(temporary)
            program = root / "transport.py"
            program.write_text(f"#!{sys.executable}\nimport json,sys\njson.loads(sys.stdin.readline())\n"
                               "print(json.dumps({'error':'actual partial reply','value':None}),flush=True)\n"
                               "json.loads(sys.stdin.readline())\n"
                               "print('actual transport failure',file=sys.stderr,flush=True)\nsys.exit(7)\n")
            program.chmod(0o700)
            directory = root / "replay"
            build = {"binary": str(program), "receipt": {"synthetic": "Python failure plumbing only"}}
            capture = dict(vars(qualify), invoke=invoke_python_script)
            with self.assertRaisesRegex(RuntimeError, "transport ended during"):
                module.record(directory, build, [str(program)], capture, review=True)
            self.assertFalse((directory / "original-1.jsonl").exists())
            self.assertFalse((directory / "candidate.jsonl").exists())
            self.assertFalse((directory / "diff.json").exists())
            self.assertTrue((directory / "provenance.json").is_file())
            transport = directory / "original-1-transport"
            partial = [json.loads(line) for line in (transport / "observations.partial.jsonl").read_text().split("\n") if line]
            self.assertEqual(len(partial), 1)
            self.assertEqual(partial[0]["id"], module.review_cases()[0]["id"])
            self.assertEqual(partial[0]["reply"]["error"], "actual partial reply")
            self.assertIn(b"actual transport failure", (transport / "stderr.raw").read_bytes())
            receipt = json.loads((transport / "transport.json").read_text())
            self.assertEqual(receipt["observations"], 1)
            self.assertIsNotNone(receipt["exit"])
            self.assertEqual(receipt["cleanup_errors"], [])

            numeric = root / "numeric-replay"
            with self.assertRaisesRegex(RuntimeError, "transport ended during"):
                module.record(numeric, build, [str(program)], capture, numeric=True)
            self.assertFalse((numeric / "diff.json").exists())
            transport = numeric / "original-1-transport"
            partial = [json.loads(line) for line in (transport / "observations.partial.jsonl").read_text().split("\n") if line]
            self.assertEqual(partial[0]["id"], module.numeric_cases()[0]["id"])
            self.assertEqual(partial[0]["reply"]["error"], "actual partial reply")
            self.assertIn(b"actual transport failure", (transport / "stderr.raw").read_bytes())

    def test_proxy_wire_capture_and_actual_short_body_are_retained(self):
        routes = {"__observe_wire": True, "/short": {"body": qualify.encoded(b"partial"), "declared_length": 99}}
        with qualify.serving(routes) as (api, requests):
            address = urllib.parse.urlsplit(api)
            connection = http.client.HTTPConnection(address.hostname, address.port, timeout=3)
            try:
                connection.putrequest("GET", "http://api.verifier.test/short")
                connection.putheader("Authorization", b"Bearer raw\xff")
                connection.endheaders()
                response = connection.getresponse()
                with self.assertRaises(http.client.IncompleteRead) as failure:
                    response.read()
                self.assertEqual(failure.exception.partial, b"partial")
                self.assertEqual(qualify.base64.b64decode(requests[0]["authorization_bytes"]), b"Bearer raw\xff")
                self.assertEqual(requests[0]["path"], "http://api.verifier.test/short")
                response.close()
            finally:
                connection.close()

    def test_six_formats_and_identities(self):
        for (os_name, arch), triple in qualify.TARGETS.items():
            with self.subTest(os=os_name, arch=arch):
                data = qualify.native(os_name, arch)
                self.assertEqual(data.count(qualify.PREFIX), 1)
                self.assertEqual(data.count(qualify.SUFFIX), 1)
                self.assertIn(qualify.VERSION.encode() + b"\0" + triple.encode(), data)
                if os_name == "linux":
                    self.assertEqual(struct.unpack_from("<H", data, 18)[0], 62 if arch == "amd64" else 183)

    def test_archive_members_and_duplicate_order(self):
        entries = [("ignored", b"other"), ("wanted", b"first"), ("wanted", b"second")]
        raw = qualify.archive(entries, zipped=False)
        with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as archive:
            actual = [(member.name, archive.extractfile(member).read()) for member in archive]
            self.assertEqual(actual, entries)
        with zipfile.ZipFile(io.BytesIO(qualify.archive(entries, zipped=True))) as archive:
            actual = [(member.filename, archive.read(member)) for member in archive.infolist()]
            self.assertEqual(actual, entries)

    def test_multistream_gzip_fixture_keeps_the_selected_member(self):
        fixture = next(case for case in qualify.cases() if case['id'] == 'archive-multistream-selected')
        raw = qualify.base64.b64decode(fixture['input']['data'])
        with tarfile.open(fileobj=io.BytesIO(raw), mode='r:gz') as archive:
            self.assertEqual(archive.extractfile('cron-person').read(), b'selected\0\xff')

    def test_raw_inputs_do_not_pass_through_text_replacement(self):
        corpus = {case['id']: case for case in qualify.cases()}
        value = qualify.base64.b64decode(corpus['argv-raw-0']['input']['raw_text'])
        self.assertEqual(value, b'v1.2.3-\xff')
        module = qualify.base64.b64decode(corpus['module-raw-0']['input']['raw_text'])
        self.assertIn(b'\\xff\\377\\u00ff', module)
        self.assertNotIn(b'\xef\xbf\xbd', value)

    def test_fixture_routes_and_cleanup(self):
        routes = {"/one?x=1": {"json": {"value": "one"}}}
        with qualify.serving(routes) as (api, requests):
            request = urllib.request.Request(api + "/one?x=1", headers={"Authorization": "Bearer fixture-token"})
            with urllib.request.urlopen(request, timeout=3) as reply:
                self.assertEqual(json.load(reply), {"value": "one"})
            self.assertEqual(requests, [{"path": "/one?x=1", "authorization": "Bearer fixture-token"}])
        with self.assertRaises(OSError):
            urllib.request.urlopen(api + "/one?x=1", timeout=1)

    def test_fixture_shutdown_uses_short_polling_and_joins_on_failure(self):
        original = qualify.http.server.ThreadingHTTPServer.serve_forever
        threads, intervals = [], []

        def serve(server, poll_interval=0.5):
            threads.append(threading.current_thread())
            intervals.append(poll_interval)
            return original(server, poll_interval=poll_interval)

        with mock.patch.object(qualify.http.server.ThreadingHTTPServer, "serve_forever", serve):
            for fail in (False, True):
                with self.subTest(fail=fail):
                    try:
                        with qualify.serving({"/": {"body": "eA=="}}, network=True) as (api, _):
                            with urllib.request.urlopen(api, timeout=3) as response:
                                self.assertEqual(response.read(), b"x")
                            if fail:
                                raise ValueError("owned fixture consumer failed")
                    except ValueError as error:
                        self.assertEqual(str(error), "owned fixture consumer failed")
                    self.assertFalse(threads[-1].is_alive())
                    with self.assertRaises(OSError):
                        urllib.request.urlopen(api, timeout=1)
        self.assertEqual(len(threads), 2)
        self.assertTrue(all(0 < interval <= 0.01 for interval in intervals))

    def test_redirect_fixtures_retain_headers_and_observations(self):
        routes = {"__observe_headers": True,
                  "/redirect": {"status": 302, "headers": {"Location": "http://child.api.verifier.test/next"}}}
        with qualify.serving(routes) as (api, requests):
            address = urllib.parse.urlsplit(api)
            connection = http.client.HTTPConnection(address.hostname, address.port, timeout=3)
            try:
                connection.request("GET", "/redirect", headers={"Host": "api.verifier.test",
                                   "Authorization": "Bearer fixture-token", "Referer": "http://api.verifier.test/start"})
                response = connection.getresponse()
                self.assertEqual(response.status, 302)
                self.assertEqual(response.getheader("Location"), "http://child.api.verifier.test/next")
                self.assertEqual(response.read(), b"")
                response.close()
            finally:
                connection.close()
            self.assertEqual(requests, [{"path": "/redirect", "authorization": "Bearer fixture-token",
                                        "host": "api.verifier.test", "referer": "http://api.verifier.test/start"}])

    def test_new_compatibility_cases_append_without_replacing_inputs(self):
        corpus = qualify.cases()
        prefix = 233 if qualify.os.name == "nt" else 235
        self.assertEqual(len(corpus[:prefix]), prefix)
        self.assertEqual(corpus[prefix:], qualify.compatibility_cases() + qualify.workflow_pagination_cases())
        cases = {case["id"]: case for case in corpus[prefix:]}
        self.assertEqual([cases[f"errno-{code}"]["input"]["code"] for code in (2, 3, 5, 32)], [2, 3, 5, 32])
        self.assertTrue(all(cases[f"redirect-same-host-{status}"]["observe_headers"] for status in (301, 302, 303, 307, 308)))
        sticky = cases["redirect-sticky-stripping"]
        destinations = [route.get("headers", {}).get("Location") for route in sticky["routes"].values()]
        self.assertIn("<other-api>/untrusted", destinations)
        self.assertIn("<named-api>/returned", destinations)
        self.assertIn("<sub-api>/child", destinations)

    def test_named_fixture_transport_fields_are_dynamic_and_evidence_is_stable(self):
        command = [sys.executable, "-B", "-u", "-c", "import sys,json\nfor line in sys.stdin:\n x=json.loads(line);assert x['api'].startswith('http://api.verifier.test:');assert x['fixture_address'].startswith('127.0.0.1:');print(json.dumps({'error':'GET '+x['api']+'/failed','stdout':'','value':None}),flush=True)"]
        case = next(case for case in qualify.compatibility_cases() if case['id'] == 'redirect-subdomain')
        one = qualify.invoke(command, [case])
        two = qualify.invoke(command, [case])
        self.assertEqual(one, two)
        self.assertEqual(one[0]['reply']['error'], 'GET <named-api>/failed')
        self.assertEqual(one[0]['requests'], [])

    def test_transport_retains_complete_multi_errors(self):
        command = [sys.executable, "-u", "-c", "import sys,json\nfor line in sys.stdin:\n x=json.loads(line);print(json.dumps({'error':'second\\nfirst','stdout':'ok: earlier\\n','value':None}),flush=True)"]
        actual = qualify.invoke(command, [{"id": "ordered", "input": {"op": "unused"}}])
        self.assertEqual(actual, [{"id": "ordered", "reply": {"error": "second\nfirst", "stdout": "ok: earlier\n", "value": None}, "requests": []}])

    def test_transport_timeout_reaps_the_owned_process(self):
        launched = []
        command = [sys.executable, "-c", "import time;time.sleep(60)"]
        real_popen = qualify.subprocess.Popen
        def start(*args, **kwargs):
            process = real_popen(*args, **kwargs)
            launched.append(process)
            return process
        with mock.patch.object(qualify.subprocess, "Popen", side_effect=start):
            with self.assertRaisesRegex(RuntimeError, "timed out during silent"):
                qualify.invoke(command,
                               [{"id": "silent", "input": {"op": "unused"}}], timeout=0.1)
        applications = [child for child in launched if child.args == command]
        self.assertEqual(len(applications), 1)
        self.assertTrue(all(child.poll() is not None for child in launched))
        self.assertTrue(all(stream.closed for stream in (
            applications[0].stdin, applications[0].stdout, applications[0].stderr)))

    def test_extra_transport_output_is_a_failure(self):
        command = [sys.executable, "-u", "-c", "import sys,json\nfor line in sys.stdin:print(json.dumps({'error':'','stdout':'','value':None}),flush=True)\nprint('unexpected',flush=True)"]
        with self.assertRaisesRegex(RuntimeError, "transport final status=0"):
            qualify.invoke(command, [{"id": "extra", "input": {"op": "unused"}}])

    def test_asset_routes_are_complete_and_never_execute_host_objects(self):
        for case in qualify.asset_cases():
            self.assertNotEqual(case.get("foreign_target"), {"Darwin": "darwin", "Windows": "windows"}.get(qualify.platform.system(), "linux"))
            with self.subTest(case=case["id"]):
                for asset in case["input"]["assets"]:
                    path = asset["browser_download_url"].removeprefix("<api>")
                    self.assertIn(path, case["routes"])
        success = next(case for case in qualify.asset_cases() if case["id"] == "verify-success")
        release = next(route["json"] for path, route in success["routes"].items() if "/releases/tags/" in path)
        self.assertEqual(release["assets"], success["input"]["assets"])


if __name__ == "__main__":
    unittest.main()
