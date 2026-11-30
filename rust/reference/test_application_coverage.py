"""Coverage accounting and real controller cleanup contracts, without Rust builds.

Synthetic LLVM records test the accounting boundary only. Python subprocesses test
supervision; neither is replacement evidence for application behavior or coverage.
"""

import copy
import gzip
import importlib.util
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch
import zipfile


SPEC = importlib.util.spec_from_file_location(
    "application_coverage", Path(__file__).with_name("application-coverage.py"))
COVERAGE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(COVERAGE)

WRAPPER_SPEC = importlib.util.spec_from_file_location(
    "application_coverage_rustc", Path(__file__).with_name("application-coverage-rustc.py"))
WRAPPER = importlib.util.module_from_spec(WRAPPER_SPEC)
WRAPPER_SPEC.loader.exec_module(WRAPPER)


def llvm_fixture(rows):
    files, functions, details = [], [], {}
    for path, lines, covered in rows:
        name = "symbol_" + str(len(files))
        files.append({"filename": str(path), "summary": {
            "lines": {"count": lines, "covered": covered},
            "functions": {"count": 1, "covered": int(covered > 0)},
        }})
        functions.append({"name": name, "count": int(covered > 0),
            "filenames": [str(path)], "regions": [[1, 1, lines, 2, int(covered > 0), 0, 0, 0]]})
        details[str(path), name] = {"count": lines, "covered": covered}
    return {"data": [{"files": files, "functions": functions}]}, details


class ApplicationCoverageContracts(unittest.TestCase):
    def test_instrument_application_and_shared_path_dependency_without_registry_or_build_scripts(self):
        arguments = ["/toolchain/rustc", "--crate-name", "cron_person", "--emit=link", "src/main.rs"]
        for manifest in ("rust/app", "rust/go-timezone-rs", "rust/app/../go-timezone-rs"):
            environment = {"CARGO_MANIFEST_DIR": str(WRAPPER.ROOT / manifest)}
            self.assertEqual(WRAPPER.compiler_arguments(arguments, environment),
                             [*arguments, "-Cinstrument-coverage"])
        for manifest in ("rust/history-rs", "rust/app-extra", "/registry/timezone"):
            environment = {"CARGO_MANIFEST_DIR": str(WRAPPER.ROOT / manifest)}
            self.assertEqual(WRAPPER.compiler_arguments(arguments, environment), arguments)
        self.assertEqual(WRAPPER.compiler_arguments(arguments, {}), arguments)
        environment = {"CARGO_MANIFEST_DIR": str(WRAPPER.ROOT / "rust/app")}
        build_script = ["/toolchain/rustc", "--crate-name", "build_script_build", "build.rs"]
        for command in (build_script, ["/toolchain/rustc", "-vV"],
                        [*arguments, "--print=file-names"], [*arguments, "--print", "cfg"]):
            self.assertEqual(WRAPPER.compiler_arguments(command, environment), command)
        self.assertEqual(arguments, ["/toolchain/rustc", "--crate-name", "cron_person",
                                     "--emit=link", "src/main.rs"])

    def test_exact_aliases_reconstruct_before_conservative_source_merge(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "rust/app/src/cli.rs"
            source.parent.mkdir(parents=True)
            (root / "rust/app/tests").mkdir()
            source.write_text("fn production() {}\n" * 14)
            alias = root / "rust/app/tests/../src/cli.rs"
            report, details = llvm_fixture([(source, 10, 7), (alias, 10, 2)])
            # A definition present only in the alias stays uncovered. Covered
            # instantiations of another definition cannot erase it or its lines.
            second = report["data"][0]["files"][1]["summary"]
            second["lines"]["count"] += 4
            second["functions"]["count"] += 1
            report["data"][0]["functions"].append({"name": "alias_only", "count": 0,
                "filenames": [str(alias)], "regions": [[11, 1, 14, 2, 0, 0, 0, 0]]})
            details[str(alias), "alias_only"] = {"count": 4, "covered": 0}
            summary = COVERAGE.application_summary(report, details, [source], root)
            self.assertEqual(summary["groups"]["first_party"]["lines"]["count"], 14)
            self.assertEqual(summary["groups"]["first_party"]["lines"]["covered"], 7)
            self.assertEqual(summary["groups"]["first_party"]["functions"]["count"], 2)
            self.assertEqual(summary["files"]["rust/app/src/cli.rs"]["uncovered_functions"], [[11, 1]])
            self.assertEqual(set(summary["compiler_mappings"]), {str(source), str(alias)})
            with self.assertRaisesRegex(ValueError, "below 90"):
                COVERAGE.LINUX.enforce(summary)
            missing = dict(details)
            del missing[str(alias), "symbol_1"]
            with self.assertRaisesRegex(ValueError, "missing exact LLVM function detail"):
                COVERAGE.application_summary(report, missing, [source], root)
            bad = copy.deepcopy(report)
            bad["data"][0]["files"][1]["summary"]["lines"]["covered"] += 1
            with self.assertRaisesRegex(ValueError, "reconstruction differs"):
                COVERAGE.application_summary(bad, details, [source], root)
            bad = copy.deepcopy(report)
            bad["data"][0]["functions"][1]["regions"][0][3] += 1
            with self.assertRaisesRegex(ValueError, "incompatible compiler alias definition"):
                COVERAGE.application_summary(bad, details, [source], root)

    def test_alias_execution_merges_but_missing_and_foreign_sources_do_not(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "rust/app/src/output.rs"
            source.parent.mkdir(parents=True)
            (root / "rust/app/tests").mkdir()
            source.write_text("fn production() {}\n" * 10)
            alias = root / "rust/app/tests/../src/output.rs"
            foreign = root / "foreign/rust/app/src/output.rs"
            report, details = llvm_fixture([(source, 10, 0), (alias, 10, 8), (foreign, 10, 10)])
            summary = COVERAGE.application_summary(report, details, [source], root)
            self.assertEqual(summary["groups"]["first_party"]["lines"]["count"], 10)
            self.assertEqual(summary["groups"]["first_party"]["lines"]["covered"], 8)
            self.assertEqual(summary["groups"]["first_party"]["functions"]["covered"], 1)
            self.assertEqual(summary["other_mapped_files"], [str(foreign)])
            report["data"][0]["files"] = [report["data"][0]["files"][2]]
            with self.assertRaisesRegex(ValueError, "missing production mappings"):
                COVERAGE.application_summary(report, details, [source], root)

    def test_function_details_keep_aliases_and_merge_only_equal_complete_r2_rows(self):
        canonical = "/home/runner/work/cron-person-cli/cron-person-cli/rust/app/src/cli.rs"
        alias = canonical.replace("/src/", "/tests/../src/")
        # Same raw symbol may occur in separate LLVM files. Resolving first
        # conflates these two valid instantiations and loses their line evidence.
        text = (f"File '{canonical}':\nName Regions Miss Cover Lines Miss Cover\n"
                "symbol 4 0 100.00% 3 0 100.00%\nTOTAL 4 0 100.00% 3 0 100.00%\n\n"
                f"File '{alias}':\nName Regions Miss Cover Lines Miss Cover\n"
                "symbol 4 4 0.00% 3 3 0.00%\nTOTAL 4 4 0.00% 3 3 0.00%\n")
        details = COVERAGE.compiler_function_details(text)
        self.assertEqual(details[canonical, "symbol"], {"count": 3, "covered": 3})
        self.assertEqual(details[alias, "symbol"], {"count": 3, "covered": 0})
        self.assertEqual(COVERAGE.compiler_function_details(text + text), details)
        # A repeat with equal line totals but different region evidence must
        # fail too. Reducing rows to line totals before checking loses this.
        for changed in ("symbol 5 0 100.00% 3 0 100.00%",
                        "symbol 4 1 75.00% 3 0 100.00%",
                        "symbol 4 0 99.99% 3 0 100.00%",
                        "symbol 4 0 100.00% 4 0 100.00%",
                        "symbol 4 0 100.00% 3 1 66.67%",
                        "symbol 4 0 100.00% 3 0 99.99%"):
            repeated = f"File '{canonical}':\n{changed}\n"
            with self.subTest(changed=changed), self.assertRaisesRegex(
                    ValueError, "conflicting exact LLVM function detail"):
                COVERAGE.compiler_function_details(text + repeated)
        # The shared parser still rejects ambiguous duplicate rows inside one
        # table; equality across independently repeated tables is the R2 case.
        with self.assertRaisesRegex(ValueError, "duplicate LLVM function"):
            COVERAGE.compiler_function_details(
                f"File '{canonical}':\nsymbol 4 0 100.00% 3 0 100.00%\n"
                "symbol 4 0 100.00% 3 0 100.00%\n")

    def test_export_requests_alias_function_details_and_retains_complete_report(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "rust/app/src/cli.rs"
            source.parent.mkdir(parents=True)
            (root / "rust/app/tests").mkdir()
            source.write_text("fn production() {}\n")
            alias = root / "rust/app/tests/../src/cli.rs"
            report, _ = llvm_fixture([(source, 1, 1), (alias, 1, 0)])

            class FixtureQualification(COVERAGE.Qualification):
                def command(self, name, argv, timeout=900, env=None):
                    if name == "coverage-sysroot":
                        return str(root / "sysroot").encode()
                    if name == "coverage-export":
                        output = json.dumps(report).encode()
                        (self.run.state / "coverage-export.log").write_bytes(output)
                        return output
                    if name == "coverage-functions":
                        self.requested_filenames = [str(arg) for arg in argv]
                        # Exercise complete tables independently of the real
                        # R3 normalized-path boundary tested below.
                        selected = []
                        for index, path in enumerate((source, alias)):
                            if str(path) in argv:
                                missed = index
                                percent = "100.00%" if not missed else "0.00%"
                                selected.append(f"File '{path}':\nsymbol_{index} 1 {missed} {percent} 1 {missed} {percent}\n")
                        return "\n".join(selected).encode()
                    if name == "coverage-llvm-version":
                        return b"LLVM fixture: accounting boundary only"
                    if name != "coverage-merge":
                        raise AssertionError(f"unexpected command: {name}")
                    return b""

            qualification = FixtureQualification(root / "evidence", root / "tool")
            scratch = root / "profiles"
            scratch.mkdir()
            (scratch / "child.profraw").write_bytes(b"profile fixture: not native evidence")
            binary = root / "binary"
            binary.write_bytes(b"object fixture: not executable")
            with patch.object(COVERAGE, "ROOT", root):
                qualification.export(scratch, {"fixture": binary}, [source])
            self.assertIn(str(alias), qualification.requested_filenames)
            saved = json.loads((qualification.run.state / "coverage-summary.json").read_text())
            self.assertEqual(saved["groups"]["first_party"]["lines"]["count"], 1)
            self.assertEqual(len(saved["compiler_mappings"]), 2)
            retained = gzip.decompress((qualification.run.state / "coverage.json.gz").read_bytes())
            self.assertEqual(json.loads(retained), report)

    def test_actual_r3_symbol_views_preserve_mapped_blank_and_rounded_counter_truth(self):
        # Exact retained R3 view structure, including 1351 rendered as 1.35k.
        # These transcripts test parsing, not new execution or app acceptance.
        filename = "/home/runner/work/cron-person-cli/cron-person-cli/rust/app/tests/../src/cli.rs"
        symbols = ["_RNCNvNtCs2pZxNywXMB9_11help_parser3cli11parse_flags0B5_",
            "_RNvNtCs2pZxNywXMB9_11help_parser3cli15quote_shorthand",
            "_RNCNvNtCs2pZxNywXMB9_11help_parser3cli10store_path0B5_"]
        requested = [{"filename": filename, "symbol": symbols[0], "function_count": 1351,
                "primary_regions": [[97, 53, 97, 58, 1351, 0, 0, 0],
                    [97, 62, 97, 66, 1351, 0, 0, 0]]},
            {"filename": filename, "symbol": symbols[1], "function_count": 2,
                "primary_regions": [[392, 1, 392, 40, 2, 0, 0, 0],
                    [393, 11, 393, 16, 2, 0, 0, 0], [394, 18, 394, 32, 0, 0, 0, 0],
                    [395, 17, 395, 30, 0, 0, 0, 0], [397, 24, 397, 53, 2, 0, 0, 0],
                    [398, 26, 398, 73, 2, 0, 0, 0], [399, 13, 399, 20, 2, 0, 0, 0],
                    [399, 29, 399, 57, 2, 0, 0, 0], [399, 30, 399, 36, 2, 0, 0, 0],
                    [399, 37, 399, 38, 2, 0, 0, 0], [402, 1, 402, 2, 2, 0, 0, 0]]},
            {"filename": filename, "symbol": symbols[2], "function_count": 0,
                "primary_regions": [[469, 58, 469, 59, 0, 0, 0, 0],
                    [470, 13, 470, 82, 0, 0, 0, 0], [470, 35, 470, 64, 0, 0, 0, 0],
                    [471, 9, 471, 10, 0, 0, 0, 0]]}]
        text = (symbols[0] + ":\n"
            "   97|  1.35k|            let split = name.iter().position(|byte| *byte == b'=');\n\n"
            + symbols[1] + ":\n"
            "  392|      2|fn quote_shorthand(short: u8) -> String {\n"
            "  393|      2|    match short {\n"
            "  394|      0|        b'\\'' => \"'\\\\''\".into(),\n"
            "  395|      0|        b'\"' => \"'\\\"'\".into(),\n"
            "  396|       |        _ => {\n"
            "  397|      2|            let rune = char::from(short).to_string();\n"
            "  398|      2|            let quoted = cronrc_rs::port::native::quote(rune.as_bytes());\n"
            "  399|      2|            format!(\"'{}'\", &quoted[1..quoted.len() - 1])\n"
            "  400|       |        }\n"
            "  401|       |    }\n"
            "  402|      2|}\n\n"
            + symbols[2] + ":\n"
            "  469|      0|        _ => store::default_store_path().map_err(|error| {\n"
            "  470|      0|            store::Error::Context(\"resolving store path\".into(), Box::new(error))\n"
            "  471|      0|        })?,\n")
        details, evidence = COVERAGE.compiler_function_views(text, requested)
        self.assertEqual([details[filename, symbol] for symbol in symbols],
            [{"count": 1, "covered": 1}, {"count": 8, "covered": 6}, {"count": 3, "covered": 0}])
        self.assertEqual(evidence[0]["function_count"], 1351)
        self.assertEqual(evidence[0]["lines"][0]["display_count"], "1.35k")
        self.assertEqual([row["line"] for row in evidence[1]["lines"] if not row["mapped"]], [396, 400, 401])
        for bad in (text.replace("  1.35k|", "     -1|"), text.replace("  1.35k|", "    NaN|"),
                    text.replace("  1.35k|", "  0.00k|"), text.replace("   97|", "   98|", 1),
                    text.replace("  396|       |        _ => {\n", ""),
                    text + symbols[0] + ":\n   97|      1|duplicate\n",
                    text + "unrequested_symbol:\n", text.replace(symbols[2] + ":", "foreign_symbol:")):
            with self.subTest(bad=bad[-100:]), self.assertRaises(ValueError):
                COVERAGE.compiler_function_views(bad, requested)
        with self.assertRaisesRegex(ValueError, "ambiguous requested"):
            COVERAGE.compiler_function_views(text, requested + [requested[0]])

    def test_missing_symbol_binding_rejects_a_foreign_or_other_alias_collision(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "rust/app/src/cli.rs"
            source.parent.mkdir(parents=True)
            source.write_text("fn production() {}\n")
            report, _ = llvm_fixture([(source, 1, 1)])
            first = report["data"][0]["functions"][0]
            for other in (str(source), str(root / "rust/app/tests/../src/cli.rs"),
                          str(root / "dependency.rs")):
                collided = copy.deepcopy(report)
                collided["data"][0]["functions"].append(dict(first, filenames=[other]))
                with self.subTest(other=other), self.assertRaisesRegex(ValueError, "ambiguous LLVM"):
                    COVERAGE.missing_alias_functions(collided, {}, [source], root)

    def test_missing_alias_views_reconstruct_or_preserve_timeout_and_other_batch_evidence(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "rust/app/src/cli.rs"
            source.parent.mkdir(parents=True)
            (root / "rust/app/tests").mkdir()
            source.write_text("fn production() {}\n" * 34)
            alias = root / "rust/app/tests/../src/cli.rs"
            report, _ = llvm_fixture([(source, 1, 1), (alias, 33, 32)])
            report["data"][0]["files"][1]["summary"]["functions"] = {"count": 33, "covered": 32}
            report["data"][0]["functions"] = report["data"][0]["functions"][:1]
            # More than one bounded show batch, including an uncovered alias
            # definition that must remain in the production denominator.
            for index in range(33):
                count = int(index > 0)
                report["data"][0]["functions"].append({
                    "name": f"_R_alias_{index:02d}$", "count": count,
                    "filenames": [str(alias)],
                    "regions": [[index + 2, 1, index + 2, 8, count, 0, 0, 0]]})

            class FixtureQualification(COVERAGE.Qualification):
                def command(self, name, argv, timeout=900, env=None):
                    if name == "coverage-sysroot":
                        return str(root / "sysroot").encode()
                    if name == "coverage-export":
                        output = json.dumps(report).encode()
                        (self.run.state / "coverage-export.log").write_bytes(output)
                        return output
                    if name == "coverage-functions":
                        # R2 prints canonical tables again for ../ arguments.
                        block = f"File '{source}':\nsymbol_0 1 0 100.00% 1 0 100.00%\n"
                        return (block + block).encode()
                    if name.startswith("coverage-alias-show-"):
                        self.views.append((name, [str(arg) for arg in argv], timeout))
                        if self.fail and name.endswith("-0"):
                            raise subprocess.TimeoutExpired(argv, timeout,
                                output=b"partial LLVM view fixture\n", stderr=b"fixture timeout\n")
                        expression = next(str(arg).split("=", 1)[1] for arg in argv
                            if str(arg).startswith("--name-regex="))
                        output = "\n".join(f"{function['name']}:\n"
                            f"{function['regions'][0][0]:5d}|{function['count']:7d}|fn production() {{}}\n"
                            for function in report["data"][0]["functions"]
                            if COVERAGE.re.fullmatch(expression, function["name"]))
                        (self.run.state / (name + ".log")).write_text(output)
                        return output.encode()
                    if name == "coverage-llvm-version":
                        return b"LLVM fixture: accounting boundary only"
                    if name != "coverage-merge":
                        raise AssertionError(f"unexpected command: {name}")
                    return b""

            scratch = root / "profiles"
            scratch.mkdir()
            (scratch / "child.profraw").write_bytes(b"profile fixture, not native evidence")
            binary = root / "binary"
            binary.write_bytes(b"object fixture, not executable")
            for fail in (True, False):
                qualification = FixtureQualification(root / f"evidence-{fail}", root / "unused-tool")
                qualification.views, qualification.fail = [], fail
                with patch.object(COVERAGE, "ROOT", root):
                    if fail:
                        with self.assertRaisesRegex(ValueError, "missing exact LLVM function detail"):
                            qualification.export(scratch, {"fixture": binary}, [source])
                    else:
                        qualification.export(scratch, {"fixture": binary}, [source])
                diagnostic = json.loads((qualification.run.state / "coverage-alias-diagnostic.json").read_text())
                self.assertEqual(diagnostic["missing_instantiations"], 33)
                self.assertEqual([len(query["functions"]) for query in diagnostic["queries"]], [32, 1])
                for index, query in enumerate(diagnostic["queries"]):
                    self.assertEqual(query["timeout_seconds"], 30)
                    phase = json.loads((qualification.run.state / query["phase"]).read_text())
                    self.assertEqual(phase["status"], "failed" if fail and index == 0 else "passed")
                    if fail and index == 0:
                        self.assertEqual(phase["type"], "TimeoutExpired")
                        self.assertEqual((qualification.run.state / query["partial_output_on_timeout"]).read_bytes(),
                            b"partial LLVM view fixture\n\n--- stderr ---\nfixture timeout\n")
                self.assertEqual(len(qualification.views), 2)
                for name, arguments, timeout in qualification.views:
                    self.assertEqual(arguments[1], "show")
                    self.assertNotIn(str(source), arguments)
                    self.assertNotIn(str(alias), arguments)
                    self.assertEqual(timeout, 30)
                self.assertEqual([item["name"] for item in qualification.failures],
                    ["coverage-alias-show-0"] if fail else [])
                self.assertEqual((qualification.run.state / "coverage-summary.json").exists(), not fail)
                evidence = json.loads((qualification.run.state / "coverage-alias-lines.json").read_text())
                self.assertEqual(len(evidence), 1 if fail else 33)
                if not fail:
                    saved = json.loads((qualification.run.state / "coverage-summary.json").read_text())
                    self.assertEqual(saved["groups"]["first_party"]["lines"]["count"], 34)
                    self.assertEqual(saved["groups"]["first_party"]["lines"]["covered"], 33)
                    self.assertEqual(saved["files"]["rust/app/src/cli.rs"]["uncovered_functions"], [[2, 1]])
                self.assertEqual(json.loads(gzip.decompress(
                    (qualification.run.state / "coverage.json.gz").read_bytes())), report)

    def test_r3_http_schema_requires_full_replay_and_actual_server_owned_measurement(self):
        result = {"build": ["bun", "http-run.mjs", "cron-person", "{port}"],
            "passed": 337, "total": 337, "skipped": 0, "failures": [],
            "fallback": {"cases": 0, "total": 337, "rate": 0.0, "names": []},
            "report": "owned/rust/app-cases/replay-report.md"}
        COVERAGE.validate_http_replay(result, native=True)
        original = dict(result, fallback=None)
        COVERAGE.validate_http_replay(original, native=False)
        with self.assertRaises(ValueError):
            COVERAGE.validate_http_replay(result, native=False)
        for key, value in (("passed", 336), ("total", 336), ("skipped", 1), ("skipped", False),
                           ("failures", ["changed bytes"]), ("failures", None), ("fallback", None)):
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                COVERAGE.validate_http_replay(dict(result, **{key: value}), native=True)
        for key, value in (("cases", 1), ("cases", False), ("total", 0), ("total", 336),
                           ("rate", 0.01), ("names", ["fallback-case"]), ("names", None)):
            with self.subTest(fallback_key=key, value=value), self.assertRaises(ValueError):
                COVERAGE.validate_http_replay(dict(result, fallback=dict(result["fallback"],
                    **{key: value})), native=True)
        for key in result["fallback"]:
            fallback = dict(result["fallback"])
            del fallback[key]
            with self.subTest(missing=key), self.assertRaises(ValueError):
                COVERAGE.validate_http_replay(dict(result, fallback=fallback), native=True)

        class FixtureQualification(COVERAGE.Qualification):
            def replay(self, name, executable, environment=None, native=False):
                self.assert_native = native
                self.assert_environment = environment
                COVERAGE.validate_http_replay(result, native)
                # Actual HTTP Server::start overrides the inherited fallback
                # path with its own trap. No outer file is created in R3.

        with tempfile.TemporaryDirectory() as directory:
            qualification = FixtureQualification(Path(directory) / "evidence", Path(directory) / "tool")
            qualification.native_http_replay(Path(directory) / "candidate")
            self.assertTrue(qualification.assert_native)
            self.assertEqual(qualification.assert_environment["CRON_PERSON_GO_REFERENCE"],
                str(qualification.run.state / "absent-http-go-reference"))
            self.assertFalse((qualification.run.state / "native-http-fallback.log").exists())

    def test_http_replay_keeps_original_corpus_and_failed_reports(self):
        result = {"passed": 337, "total": 337, "skipped": 0, "failures": [],
            "fallback": {"cases": 0, "total": 337, "rate": 0.0, "names": []}}

        class FixtureQualification(COVERAGE.Qualification):
            change_corpus = False

            def command(self, name, argv, timeout=900, env=None):
                copied = Path(argv[3]) / "rust/app-cases"
                (copied / "replay-report.md").write_text("actual boundary report\n")
                if self.change_corpus:
                    (copied / "case.toml").write_text("changed expectation\n")
                output = json.dumps(result).encode()
                (self.run.state / (name + ".log")).write_bytes(output + b"\n--- stderr ---\n")
                return output

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            baseline = root / "baseline"
            baseline.mkdir()
            (baseline / "case.toml").write_text("original expectation\n")
            (root / ".tmp").mkdir()
            qualification = FixtureQualification(root / "evidence", root / "tool")
            with patch.object(COVERAGE, "ROOT", root), patch.object(COVERAGE.DASHBOARD, "BASELINE", baseline):
                with self.assertRaisesRegex(RuntimeError, "identity was not verified"):
                    qualification.replay("unverified", root / "candidate", native=True)
                qualification.tool_valid = True
                qualification.replay("native", root / "candidate", native=True)
                self.assertEqual((baseline / "case.toml").read_text(), "original expectation\n")
                qualification.change_corpus = True
                with self.assertRaisesRegex(ValueError, "changed its copied original"):
                    qualification.replay("changed", root / "candidate", native=True)
                self.assertEqual(json.loads((qualification.run.state / "changed-result.json").read_bytes()), result)
                self.assertEqual((qualification.run.state / "changed-report.md").read_text(), "actual boundary report\n")
                self.assertEqual(list((root / ".tmp").iterdir()), [])

    def test_uncovered_front_door_cannot_be_masked_by_covered_dependencies(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "rust/app/src"
            app.mkdir(parents=True)
            shared = root / "rust/go-timezone-rs/src/lib.rs"
            shared.parent.mkdir(parents=True)
            shared.write_text("pub fn lookup() {\n" + "\n" * 4 + "}\n")
            main, original = app / "main.rs", app / "original.rs"
            main.write_text("fn main() {}\n")
            original.write_text("pub fn run() {\n" + "\n" * 8 + "}\n")
            dependency = root / "rust/runner-rs/src/runner.rs"
            dependency.parent.mkdir(parents=True)
            dependency.write_text("pub fn run() {}\n")
            report, details = llvm_fixture([(main, 1, 1), (original, 10, 0), (shared, 6, 0), (dependency, 500, 500)])
            sources = COVERAGE.source_scope(root)
            summary = COVERAGE.application_summary(report, details, sources, root)
            self.assertEqual(summary["groups"]["first_party"]["lines"], {
                "count": 17, "covered": 1, "percent": 100 / 17})
            self.assertEqual(summary["other_mapped_files"], [str(dependency)])
            with self.assertRaisesRegex(ValueError, "below 90"):
                COVERAGE.LINUX.enforce(summary)
            # Missing fallback mappings must fail, rather than reduce the denominator.
            report["data"][0]["files"] = report["data"][0]["files"][:1]
            with self.assertRaisesRegex(ValueError, "missing production mappings"):
                COVERAGE.application_summary(report, details, sources, root)

    def test_inconsistent_llvm_totals_are_not_accepted_as_coverage(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "rust/app/src/main.rs"
            source.parent.mkdir(parents=True)
            source.write_text("fn main() {}\n")
            report, details = llvm_fixture([(source, 1, 1)])
            report["data"][0]["files"][0]["summary"]["functions"]["count"] = 2
            with self.assertRaisesRegex(ValueError, "reconstruction differs"):
                COVERAGE.application_summary(report, details, [source], root)

    @unittest.skipUnless(os.name == "posix", "Linux coverage source containment")
    def test_inventory_includes_nested_dispatch_and_rejects_symlink_escape(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "rust/app/src"
            (app / "units").mkdir(parents=True)
            (root / "rust/go-timezone-rs/src").mkdir(parents=True)
            for name in ("main.rs", "original.rs", "units/mod.rs"):
                (app / name).write_text("fn production() {}\n")
            self.assertEqual(len(COVERAGE.source_scope(root)), 3)
            outside = root / "outside.rs"
            outside.write_text("fn outside() {}\n")
            (app / "escaped.rs").symlink_to(outside)
            with self.assertRaisesRegex(ValueError, "escapes its inventory"):
                COVERAGE.source_scope(root)

    def timezone_inventory_fixture(self, root):
        names = set(COVERAGE.LINUX_PLATFORM_EXCLUSIONS) | set(COVERAGE.LINUX_CFG_SOURCES)
        names.add("rust/app/src/main.rs")
        names.update(("rust/app/src/units/history_timezone/mod.rs", "rust/go-timezone-rs/src/unix.rs",
                      "rust/go-timezone-rs/src/posix.rs"))
        for name in names:
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes((COVERAGE.ROOT / name).read_bytes())

    def test_linux_inventory_accounts_for_only_the_two_audited_windows_exclusions(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.timezone_inventory_fixture(root)
            # A Windows-looking name and a cfg inside a file confer no exemption.
            unknown = root / "rust/app/src/units/other_windows.rs"
            unknown.write_text("#[cfg(windows)] fn optional() {}\nfn production() {}\n")
            sources, excluded = COVERAGE.source_inventory(root)
            omitted = {item["path"]: item for item in excluded}
            self.assertEqual(set(omitted), {
                "rust/go-timezone-rs/src/windows.rs",
                "rust/go-timezone-rs/src/windows_abbreviations.rs"})
            self.assertIn(unknown, sources)
            included = {path.relative_to(root).as_posix() for path in sources}
            all_files = {path.relative_to(root).as_posix() for name in COVERAGE.SOURCE_DIRECTORIES
                         for path in (root / name).rglob("*.rs")}
            self.assertEqual(included | set(omitted), all_files)
            self.assertFalse(included & set(omitted))
            self.assertTrue({"rust/go-timezone-rs/src/lib.rs", "rust/go-timezone-rs/src/posix.rs",
                             "rust/go-timezone-rs/src/unix.rs", "rust/app/src/units/history_timezone/mod.rs"} <= included)
            for name, item in omitted.items():
                self.assertEqual(item["sha256"], COVERAGE.DASHBOARD.digest(root / name))
                self.assertTrue(item["reason"])
                self.assertEqual(item["cfg_sources"], {name: COVERAGE.LINUX_CFG_SOURCES[name]
                    for name in COVERAGE.LINUX_PLATFORM_EXCLUSIONS[name]["cfg_sources"]})
            report, details = llvm_fixture([(path, 1, 1) for path in sources if path != unknown])
            with self.assertRaisesRegex(ValueError, "missing production mappings.*other_windows.rs"):
                COVERAGE.application_summary(report, details, sources, root)
            report, details = llvm_fixture([(path, 1, 1) for path in sources])
            summary = COVERAGE.application_summary(report, details, sources, root)
            self.assertEqual(summary["groups"]["first_party"]["lines"]["count"], len(sources))

    def test_linux_exclusions_fail_closed_when_audited_module_boundaries_change(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.timezone_inventory_fixture(root)
            for name in COVERAGE.LINUX_CFG_SOURCES:
                path = root / name
                original = path.read_bytes()
                path.write_bytes(original.replace(b"#[cfg(windows)]", b"#[cfg(unix)]")
                    if name.endswith("lib.rs") else original + b"\nmod another_module;\n")
                try:
                    with self.subTest(source=name), self.assertRaisesRegex(ValueError, "fresh module reachability audit"):
                        COVERAGE.source_inventory(root)
                finally:
                    path.write_bytes(original)

    def test_all_raw_profiles_survive_including_empty_and_corrupt_children(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            scratch, state = root / "scratch", root / "state"
            scratch.mkdir()
            state.mkdir()
            values = {"normal.profraw": b"profile-fixture", "empty.profraw": b"", "bad.profraw": b"bad"}
            for name, data in values.items():
                (scratch / name).write_bytes(data)
            profiles = COVERAGE.retain_profiles(state, scratch)
            self.assertEqual({path.name for path in profiles}, set(values))
            with zipfile.ZipFile(state / "coverage-raw-profiles.zip") as archive:
                for name, data in values.items():
                    self.assertEqual(archive.read(name), data)
                records = json.loads(archive.read("coverage-profiles.json"))
                self.assertEqual({item["name"]: item["bytes"] for item in records},
                                 {name: len(data) for name, data in values.items()})

    def test_failed_real_suite_still_exports_denominator_and_cannot_become_success(self):
        class FixtureQualification(COVERAGE.Qualification):
            def consumers(self, _reference):
                self.assert_wrapper_environment = dict(self.run.env)
                self.check("fixture-suite", lambda: self.command("fixture-suite",
                    [sys.executable, "-c", "raise SystemExit(7)"]))
                Path(self.run.env["LLVM_PROFILE_FILE"].replace("%p", "fixture")).write_bytes(b"fixture")
                return {}

            def export(self, scratch, _paths, _sources):
                COVERAGE.retain_profiles(self.run.state, scratch)
                self.write("coverage-summary.json", {"fixture_denominator_exported": True})

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            qualification = FixtureQualification(root / "evidence", root / "unused-tool")
            original_environment = dict(qualification.run.env)
            qualification.coverage(None)
            self.assertEqual(qualification.assert_wrapper_environment["RUSTC_WRAPPER"],
                             str(COVERAGE.ROOT / "rust/reference/application-coverage-rustc.py"))
            self.assertNotIn("RUSTC_WORKSPACE_WRAPPER", qualification.assert_wrapper_environment)
            self.assertEqual(qualification.run.env, original_environment)
            result = json.loads((qualification.run.state / "coverage-summary.json").read_text())
            self.assertTrue(result["fixture_denominator_exported"])
            scope = json.loads((qualification.run.state / "coverage-source-scope.json").read_text())
            self.assertEqual(scope["platform"], "linux")
            self.assertEqual({item["path"] for item in scope["omitted_application_files"]},
                             set(COVERAGE.LINUX_PLATFORM_EXCLUSIONS))
            self.assertTrue(all(item["sha256"] and item["cfg_sources"]
                                for item in scope["omitted_application_files"]))
            self.assertFalse(set(scope["sources"]) & set(COVERAGE.LINUX_PLATFORM_EXCLUSIONS))
            self.assertEqual([item["name"] for item in qualification.failures], ["fixture-suite"])
            self.assertEqual(qualification.run.results[0]["exit"], 7)

    @unittest.skipUnless(os.name == "posix", "native Linux coverage signal contract")
    def test_sigterm_reaps_consumer_retains_profiles_and_removes_owned_scratch(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            script = root / "cancel.py"
            controller = Path(__file__).with_name("application-coverage.py").resolve()
            script.write_text("\n".join((
                "import importlib.util,json,os,pathlib,sys,tempfile",
                f"spec=importlib.util.spec_from_file_location('coverage',{str(controller)!r})",
                "app=importlib.util.module_from_spec(spec);spec.loader.exec_module(app)",
                "class FixtureQualification(app.Qualification):",
                " def qualify(self):",
                "  with app.LINUX.coverage_profile_directory(self.run.state,self.run.state.parent) as scratch:",
                "   self.write('owned-scratch.json',str(scratch))",
                "   (scratch/'child.profraw').write_bytes(b'child-profile-fixture')",
                "   program=\"import os,pathlib,time;pathlib.Path('ready.pid').write_text(str(os.getpid()));time.sleep(60)\"",
                "   with self.run.child([sys.executable,'-c',program],cwd=self.run.state) as child:",
                "    child.wait(timeout=30)",
                "  return []",
                "app.Qualification=FixtureQualification",
                "raise SystemExit(app.main())",
                "")))
            evidence = root / "evidence"
            child = subprocess.Popen([sys.executable, script, "--evidence", evidence, "--tool", script],
                                     stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
            consumer = None
            try:
                ready = evidence / "ready.pid"
                deadline = time.monotonic() + 5
                while not ready.exists() or not ready.read_text():
                    self.assertIsNone(child.poll())
                    if time.monotonic() >= deadline:
                        self.fail("coverage consumer never became ready")
                    time.sleep(0.01)
                consumer = int(ready.read_text())
                child.send_signal(signal.SIGTERM)
                _, error = child.communicate(timeout=7)
                self.assertNotEqual(child.returncode, 0)
                self.assertIn(b"cancelled by signal", error)
                with self.assertRaises(ProcessLookupError):
                    os.kill(consumer, 0)
                scratch = Path(json.loads((evidence / "owned-scratch.json").read_text()))
                self.assertFalse(scratch.exists())
                with zipfile.ZipFile(evidence / "coverage-failed-profiles.zip") as archive:
                    self.assertEqual(archive.read("child.profraw"), b"child-profile-fixture")
            finally:
                for pid in (consumer, child.pid):
                    if pid is not None:
                        try:
                            os.killpg(pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                child.communicate(timeout=5)

    def test_successful_consumer_finishes_its_exit_profile_before_cleanup(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            qualification = COVERAGE.Qualification(root / "evidence", root / "unused-tool")
            profile = root / "exit.profraw"
            program = ("import atexit,pathlib,sys;"
                       f"atexit.register(lambda:pathlib.Path({str(profile)!r}).write_bytes(b'finished'));"
                       "sys.stdout.write('ready\\n');sys.stdout.flush();sys.stdin.buffer.read()")
            with COVERAGE.LINUX.coverage_exit_barrier(qualification.run):
                with qualification.run.child([sys.executable, "-c", program]) as child:
                    self.assertEqual(child.stdout.readline(), b"ready\n")
            self.assertEqual(profile.read_bytes(), b"finished")
            exits = json.loads((qualification.run.state / "coverage-consumer-exits.json").read_text())
            self.assertEqual([item["exit"] for item in exits], [0])

    def test_existing_evidence_cannot_reuse_stale_profiles_or_results(self):
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaisesRegex(ValueError, "invocation-owned and new"):
                COVERAGE.Qualification(Path(directory), Path(directory) / "unused-tool")


if __name__ == "__main__":
    unittest.main()
