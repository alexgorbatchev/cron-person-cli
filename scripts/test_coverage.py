"""Coverage orchestration contracts; native controllers are tested separately."""
import argparse
import contextlib
import io
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

import coverage as command


class CoverageCommand(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix='coverage-command-contract-')
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        patch = mock.patch.object(command, 'ROOT', self.root)
        patch.start()
        self.addCleanup(patch.stop)
        for name, value in (('system', 'Linux'), ('machine', 'x86_64')):
            patch = mock.patch.object(command.platform, name, return_value=value)
            patch.start()
            self.addCleanup(patch.stop)
        self.output = contextlib.redirect_stdout(io.StringIO())
        self.output.__enter__()
        self.addCleanup(self.output.__exit__, None, None, None)

    def invoke(self, unit='all', measure=None):
        tool = self.root / 'qualified-tool'
        tool.write_bytes(b'not executed')
        with mock.patch.object(command.Coverage, 'measure', side_effect=measure) as action:
            status = command.main(['--unit', unit, '--tool', str(tool)])
        evidence, = (self.root / '.state').iterdir()
        return status, json.loads((evidence / 'result.json').read_text()), action

    def test_full_scope_includes_real_consumers_and_original_go(self):
        status, report, action = self.invoke()
        self.assertEqual(action.call_args.args[0], command.PACKAGES)
        self.assertTrue({'app', 'dashboard', 'verifier', 'go', 'runner', 'history',
                         'crontab-sync'}.issubset(report['units']))
        # Returning without measuring every requested unit cannot manufacture success.
        self.assertEqual(status, 1)
        self.assertFalse(report['complete'])

    def test_missing_tool_fails_before_creating_evidence(self):
        with mock.patch.dict(os.environ, {}, clear=True), contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as error:
                command.main([])
        self.assertEqual(error.exception.code, 2)
        self.assertFalse((self.root / '.state').exists())

    def test_foreign_host_fails_before_invoking_a_controller(self):
        with mock.patch.object(command.platform, 'machine', return_value='aarch64'), \
                contextlib.redirect_stderr(io.StringIO()), mock.patch.object(command.Coverage, 'measure') as run:
            with self.assertRaises(SystemExit):
                command.main(['--unit', 'runner'])
        run.assert_not_called()

    def test_existing_evidence_is_preserved(self):
        evidence = self.root / '.state/prior'
        evidence.mkdir(parents=True)
        (evidence / 'keep').write_bytes(b'original')
        with self.assertRaises(FileExistsError):
            command.main(['--unit', 'go', '--evidence', str(evidence)])
        self.assertEqual((evidence / 'keep').read_bytes(), b'original')

    def test_independent_package_failure_continues_without_hiding_failure(self):
        evidence = self.root / 'owned'
        evidence.mkdir()
        run = command.Coverage(evidence, None)
        with mock.patch.object(command.development_tests, 'pin_reference'), \
                mock.patch.object(run, 'package', side_effect=[ValueError('real failure'), None]) as package:
            run.measure(('runner', 'history'))
        self.assertEqual(package.call_count, 2)
        self.assertFalse(run.phases[0]['passed'])
        self.assertEqual(run.phases[0]['error'], 'real failure')
        self.assertTrue(run.phases[1]['passed'])

    def test_cancellation_retains_failure_and_stops_remaining_units(self):
        status, report, _ = self.invoke('runner', command.rust_release.CommandCancelled(signal.SIGTERM))
        self.assertEqual(status, 128 + signal.SIGTERM)
        self.assertFalse(report['complete'])
        self.assertIn('cancelled by signal', report['error'])

    def test_native_library_uses_existing_prepare_and_coverage_then_retires_only_its_helpers(self):
        evidence = self.root / 'owned'
        evidence.mkdir()
        run = command.Coverage(evidence, None)
        run.env.update(PATH='pinned-path', GOTOOLCHAIN='local', GOENV='off')
        fixture = evidence / 'runner'
        fixture.mkdir()
        (fixture / 'runner-native').write_bytes(b'completed owned helper')
        (fixture / 'coverage.json.gz').write_bytes(b'retained evidence')
        qualification = mock.Mock(run=SimpleNamespace(env={'FIXTURE_GUARD': 'preserved'}))
        module = SimpleNamespace(Qualification=mock.Mock(return_value=qualification))
        with mock.patch.object(command.development_tests, 'load', return_value=module) as load:
            run.package('runner')
        self.assertEqual(load.call_args.args[1], 'linux-qualification.py')
        qualification.prepare.assert_called_once_with()
        qualification.coverage.assert_called_once_with()
        self.assertEqual(qualification.run.env['FIXTURE_GUARD'], 'preserved')
        self.assertEqual(qualification.run.env['PATH'], 'pinned-path')
        self.assertFalse((fixture / 'runner-native').exists())
        self.assertEqual((fixture / 'coverage.json.gz').read_bytes(), b'retained evidence')
        self.assertEqual(json.loads((fixture / 'completed-fixture-cleanup.json').read_text())[0]['name'],
                         'runner-native')

    def test_failed_library_keeps_its_diagnostic_helper_and_skips_dependent_coverage(self):
        evidence = self.root / 'owned'
        evidence.mkdir()
        run = command.Coverage(evidence, None)
        run.env.update(PATH='pinned-path', GOTOOLCHAIN='local', GOENV='off')
        fixture = evidence / 'runner'
        fixture.mkdir()
        (fixture / 'runner-native').write_bytes(b'failed fixture')
        qualification = mock.Mock(run=SimpleNamespace(env={}))
        qualification.prepare.side_effect = ValueError('prepare failed')
        with mock.patch.object(command.development_tests, 'load', return_value=SimpleNamespace(
                Qualification=mock.Mock(return_value=qualification))):
            with self.assertRaisesRegex(ValueError, 'prepare failed'):
                run.package('runner')
        qualification.coverage.assert_not_called()
        self.assertEqual((fixture / 'runner-native').read_bytes(), b'failed fixture')

    def test_application_failure_is_not_accepted_and_native_missing_fallback_guard_survives(self):
        run = command.Coverage(self.root, self.root / 'tool')
        run.env.update(PATH='pinned-path', GOTOOLCHAIN='local', GOENV='off')
        qualification = mock.Mock(run=SimpleNamespace(env={'CRON_PERSON_GO_REFERENCE': '/missing'}))
        qualification.qualify.return_value = [{'name': 'http-replay', 'error': 'actual mismatch'}]
        with mock.patch.object(command.development_tests, 'load', return_value=SimpleNamespace(
                Qualification=mock.Mock(return_value=qualification))) as load:
            with self.assertRaisesRegex(ValueError, '1 failed checks'):
                run.package('app')
        self.assertEqual(load.call_args.args[1], 'application-coverage.py')
        self.assertEqual(qualification.run.env['CRON_PERSON_GO_REFERENCE'], '/missing')

    def test_command_keeps_partial_failure_bytes_and_requests_process_cleanup(self):
        run = command.Coverage(self.root, None)
        failure = subprocess.CalledProcessError(9, ['fixture'], b'partial output', b'actual error')
        with mock.patch.object(command.rust_release, 'run_owned', side_effect=failure) as owned:
            with self.assertRaises(subprocess.CalledProcessError):
                run.command('actual-failure', ['fixture'])
        self.assertTrue(owned.call_args.kwargs['cleanup_success'])
        self.assertEqual((self.root / 'actual-failure.stdout.log').read_bytes(), b'partial output')
        self.assertEqual((self.root / 'actual-failure.stderr.log').read_bytes(), b'actual error')
        self.assertEqual(run.commands[0]['status'], 9)


if __name__ == '__main__':
    unittest.main()
