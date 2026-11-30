"""Hermetic controller checks; these establish no Rust or Go parity."""
import importlib.util
import http.client
import io
import json
from pathlib import Path
import struct
import sys
import tarfile
import unittest
import urllib.request
import urllib.parse
import zipfile
from unittest import mock

spec = importlib.util.spec_from_file_location("qualify", Path(__file__).with_name("qualify.py"))
qualify = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qualify)


class FixtureContracts(unittest.TestCase):
    def test_corpus_is_unique_and_complete(self):
        corpus = qualify.cases()
        self.assertEqual(len({case["id"] for case in corpus}), len(corpus))
        self.assertGreater(len(corpus), 180)
        self.assertTrue(all("input" in case for case in corpus))
        self.assertTrue(any(case.get("ordering_probe") for case in corpus))
        self.assertEqual(qualify.cases(), corpus)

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
        self.assertEqual(len(corpus[:235]), 235)
        self.assertEqual(corpus[235:], qualify.compatibility_cases())
        cases = {case["id"]: case for case in corpus[235:]}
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
        real_popen = qualify.subprocess.Popen
        def start(*args, **kwargs):
            process = real_popen(*args, **kwargs)
            launched.append(process)
            return process
        with mock.patch.object(qualify.subprocess, "Popen", side_effect=start):
            with self.assertRaisesRegex(RuntimeError, "timed out during silent"):
                qualify.invoke([sys.executable, "-c", "import time;time.sleep(60)"],
                               [{"id": "silent", "input": {"op": "unused"}}], timeout=0.1)
        self.assertEqual(len(launched), 1)
        self.assertIsNotNone(launched[0].poll())
        self.assertTrue(launched[0].stdin.closed)
        self.assertTrue(launched[0].stdout.closed)
        self.assertTrue(launched[0].stderr.closed)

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
