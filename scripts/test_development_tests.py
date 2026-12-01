"""Development task contracts without executing Go, Cargo or application binaries."""
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import signal
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location(
    'development_tests', Path(__file__).with_name('development_tests.py'))
DEVELOPMENT = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(DEVELOPMENT)


class DevelopmentContracts(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix='cron-person-development-contract-')
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.target = SimpleNamespace(triple='x86_64-unknown-linux-gnu',
                                      goos='linux', goarch='amd64')

    def test_reference_selection_uses_module_toolchain_and_discards_cross_flags(self):
        executable = self.root / 'bin' / ('go.exe' if os.name == 'nt' else 'go')
        executable.parent.mkdir()
        executable.write_bytes(b'not an executable; path validation only')
        run = SimpleNamespace(env={'PATH': 'existing-path', 'GOROOT': '/foreign',
                                  'GOOS': 'foreign', 'GOARCH': 'foreign',
                                  'GOFLAGS': '-trimpath', 'GOEXPERIMENT': 'foreign'},
                              command=mock.Mock(return_value=str(self.root).encode()))
        DEVELOPMENT.pin_reference(run)
        self.assertEqual(run.command.call_args.args,
                         ('select-reference-toolchain', ['go', 'env', 'GOROOT']))
        selected = run.command.call_args.kwargs['env']
        self.assertEqual(selected['GOTOOLCHAIN'], 'auto')
        self.assertEqual(selected['GOENV'], 'off')
        self.assertEqual(run.env['GOTOOLCHAIN'], 'local')
        self.assertEqual(run.env['GOENV'], 'off')
        self.assertEqual(run.env['PATH'], str(executable.parent) + os.pathsep + 'existing-path')
        for key in ('GOROOT', 'GOOS', 'GOARCH', 'GOFLAGS', 'GOEXPERIMENT'):
            self.assertNotIn(key, run.env)
            self.assertNotIn(key, selected)

    def test_reference_selection_rejects_missing_or_relative_compiler(self):
        for value in ('relative/root', str(self.root / 'absent')):
            run = SimpleNamespace(env={}, command=mock.Mock(return_value=value.encode()))
            with self.subTest(root=value), self.assertRaisesRegex(ValueError, 'absolute executable'):
                DEVELOPMENT.pin_reference(run)

    def test_app_oracle_and_every_comparison_use_owned_path_and_keyword_timeout(self):
        calls = []
        run = SimpleNamespace(state=self.root, env={})

        def command(name, argv, data=None, env=None, timeout=180, cwd=None):
            self.assertIsNone(data, 'a positional timeout became subprocess stdin')
            calls.append((name, argv, timeout))
            return b''

        run.command = command
        app = SimpleNamespace(configure=lambda item: item.env.update(
            CRON_PERSON_TEST_GO_REFERENCE='/unowned/default'),
            cargo=lambda *args: ['cargo', *args])
        history = SimpleNamespace(oracle=mock.Mock())
        DEVELOPMENT.app_tests(run, app, history, self.target)
        reference = self.root / ('cron-person-go-reference.exe' if os.name == 'nt'
                                 else 'cron-person-go-reference')
        self.assertEqual(run.env['CRON_PERSON_TEST_GO_REFERENCE'], str(reference))
        self.assertEqual(calls[0], ('build-native-go-reference',
            ['go', 'build', '-o', reference, './cmd/cron-person'], 900))
        self.assertEqual(calls[1], ('app-native-tests',
            ['cargo', 'test', self.target.triple], 1200))
        self.assertEqual([item[0] for item in calls[2:]],
                         ['fresh-go-help', 'fresh-go-help_parser', 'fresh-go-completion'])
        for _, argv, timeout in calls[2:]:
            self.assertEqual(argv[-2:], ['--', '--ignored'])
            self.assertEqual(timeout, 600)
        history.oracle.assert_called_once_with(run.command, run.env, run.state)

    def test_library_modes_reuse_platform_selection_and_prepare_bootstrap_helpers(self):
        for unit in ('bootstrap', 'store'):
            instances = []

            class TestRun:
                def __init__(self, args):
                    self.env = {}
                    self.identity = mock.Mock()
                    self.prepare = mock.Mock()
                    self.tests = mock.Mock()
                    self.command = mock.Mock()
                    instances.append(self)

            native = SimpleNamespace(UNITS=('bootstrap', 'store'), Run=TestRun,
                                     feature_modes=lambda _unit: ('plain',))
            history = SimpleNamespace(capture=mock.Mock())
            with self.subTest(unit=unit), \
                    mock.patch.object(DEVELOPMENT, 'load', side_effect=[native, history]), \
                    mock.patch.object(DEVELOPMENT, 'pin_reference') as pin, \
                    mock.patch.object(DEVELOPMENT.rust_release, 'native_target', return_value=self.target):
                DEVELOPMENT.component(unit, self.root)
            run, = instances
            pin.assert_called_once_with(run)
            run.identity.assert_called_once_with()
            history.capture.assert_called_once_with(run.command, run.env)
            self.assertEqual(run.tests.call_args_list,
                             [mock.call(unit, 'plain')])
            self.assertEqual(run.prepare.call_count, int(unit == 'bootstrap'))

    def test_focused_app_test_keeps_oracles_and_selects_exactly_one_case(self):
        run = SimpleNamespace(state=self.root, env={}, command=mock.Mock())
        app = SimpleNamespace(configure=mock.Mock(),
                              cargo=lambda *args: ['cargo', *args])
        history = SimpleNamespace(oracle=mock.Mock())
        DEVELOPMENT.app_tests(run, app, history, self.target,
                              ('execution', 'unix::signals_cancel'))
        self.assertEqual(run.command.call_count, 2)
        self.assertEqual(run.command.call_args,
                         mock.call('app-native-focused-test',
                             ['cargo', 'test', self.target.triple, '--test', 'execution',
                              'unix::signals_cancel', '--', '--exact', '--nocapture'],
                             timeout=1200))
        history.oracle.assert_called_once_with(run.command, run.env, run.state)
        app.configure.assert_called_once_with(run)

    def test_lint_captures_pinned_timezone_before_every_native_target(self):
        for unit, directory in (('app', 'app'), ('verifier', 'verify-release-rs'),
                                ('crontab-sync', 'crontab-sync-rs'),
                                ('go-timezone', 'go-timezone-rs')):
            instances = []

            class TestRun:
                def __init__(self, args):
                    self.env = {}
                    self.identity = mock.Mock()
                    self.command = mock.Mock()
                    instances.append(self)

            def capture(_command, environment):
                environment['GOROOT'] = 'audited-compiler-root'

            native = SimpleNamespace(Run=TestRun)
            history = SimpleNamespace(capture=capture)
            with self.subTest(unit=unit), \
                    mock.patch.object(DEVELOPMENT, 'load', side_effect=[native, history]), \
                    mock.patch.object(DEVELOPMENT, 'pin_reference'), \
                    mock.patch.object(DEVELOPMENT.rust_release, 'native_target', return_value=self.target):
                DEVELOPMENT.component(unit, self.root, lint=True)
            run, = instances
            self.assertEqual(run.env['GOROOT'], 'audited-compiler-root')
            command = ['cargo', 'clippy', '--manifest-path', f'rust/{directory}/Cargo.toml',
                       '--locked', '--offline', '--target', self.target.triple, '--all-targets']
            if unit == 'verifier':
                command += ['--features', 'characterization']
            run.command.assert_called_once_with(unit + '-clippy',
                [*command, '--', '-D', 'warnings'], timeout=1200)

    def test_lint_routes_to_component_without_selecting_application_tests(self):
        with mock.patch.object(DEVELOPMENT, 'ROOT', self.root), \
                mock.patch.object(DEVELOPMENT, 'component') as component:
            self.assertEqual(DEVELOPMENT.main(['app', '--lint']), 0)
        self.assertEqual(component.call_args.args[0], 'app')
        self.assertEqual(component.call_args.kwargs, {'lint': True})
        with contextlib.redirect_stderr(io.StringIO()), \
                mock.patch.object(DEVELOPMENT, 'component') as component:
            with self.assertRaises(SystemExit) as error:
                DEVELOPMENT.main(['app', '--lint', '--app-test', 'execution',
                                  '--app-test-name', 'case'])
            self.assertEqual(error.exception.code, 2)
            component.assert_not_called()

    def test_focus_requires_app_and_both_nonempty_selectors_before_creating_scratch(self):
        for args in (['app', '--app-test', 'execution'],
                     ['app', '--app-test-name', 'case'],
                     ['store', '--app-test', 'execution', '--app-test-name', 'case'],
                     ['app', '--app-test', '', '--app-test-name', 'case']):
            with self.subTest(args=args), contextlib.redirect_stderr(io.StringIO()), \
                    mock.patch.object(DEVELOPMENT, 'component') as component:
                with self.assertRaises(SystemExit) as error:
                    DEVELOPMENT.main(args)
                self.assertEqual(error.exception.code, 2)
                component.assert_not_called()

    def test_failure_retains_partial_logs_and_command_timings_before_scratch_cleanup(self):
        def fail(_unit, evidence):
            (evidence / 'partial.log').write_bytes(b'partial\xff')
            (evidence / 'commands.jsonl').write_text('{"exit":1,"seconds":0.25}\n')
            (evidence / 'identity.json').write_text('{"identity":"test"}')
            (evidence / 'compiled-reference').write_bytes(b'not retained after safe cleanup')
            raise RuntimeError('injected command failure')

        output = io.StringIO()
        with mock.patch.object(DEVELOPMENT, 'ROOT', self.root), \
                mock.patch.object(DEVELOPMENT, 'component', side_effect=fail), \
                contextlib.redirect_stderr(output):
            self.assertEqual(DEVELOPMENT.main(['app']), 1)
        receipt = json.loads(output.getvalue())
        retained = Path(receipt['evidence'])
        self.assertEqual((retained / 'partial.log').read_bytes(), b'partial\xff')
        self.assertEqual(json.loads((retained / 'commands.jsonl').read_text())['seconds'], 0.25)
        self.assertEqual(set(path.name for path in retained.iterdir()),
                         {'partial.log', 'commands.jsonl', 'identity.json'})
        self.assertEqual(list((self.root / '.tmp').iterdir()), [])

    def test_success_retains_requested_text_evidence_and_removes_executables(self):
        def succeed(_unit, evidence):
            (evidence / 'native.log').write_bytes(b'passed\xff')
            (evidence / 'commands.jsonl').write_text('{"exit":0,"seconds":0.25}\n')
            (evidence / 'identity.json').write_text('{"identity":"test"}')
            (evidence / 'compiled-reference').write_bytes(b'not retained')

        output = io.StringIO()
        with mock.patch.object(DEVELOPMENT, 'ROOT', self.root), \
                mock.patch.object(DEVELOPMENT, 'component', side_effect=succeed), \
                contextlib.redirect_stdout(output):
            self.assertEqual(DEVELOPMENT.main(['app', '--retain-success']), 0)
        receipt = json.loads(output.getvalue())
        self.assertEqual(receipt['passed'], 'app')
        retained = Path(receipt['evidence'])
        self.assertEqual((retained / 'native.log').read_bytes(), b'passed\xff')
        self.assertEqual(set(path.name for path in retained.iterdir()),
                         {'native.log', 'commands.jsonl', 'identity.json'})
        self.assertEqual(list((self.root / '.tmp').iterdir()), [])

    def test_success_removes_scratch_without_retention_by_default(self):
        with mock.patch.object(DEVELOPMENT, 'ROOT', self.root), \
                mock.patch.object(DEVELOPMENT, 'component'):
            self.assertEqual(DEVELOPMENT.main(['app']), 0)
        self.assertEqual(list((self.root / '.tmp').iterdir()), [])
        self.assertFalse((self.root / '.state').exists())

    def test_term_returns_signal_status_and_restores_callers_handlers(self):
        previous = {number: signal.getsignal(number)
                    for number in (signal.SIGTERM, signal.SIGINT)}

        def cancel(_unit, evidence):
            (evidence / 'partial.log').write_bytes(b'before cancellation\xff')
            signal.raise_signal(signal.SIGTERM)
            self.fail('cancellation did not interrupt the component')

        output = io.StringIO()
        with mock.patch.object(DEVELOPMENT, 'ROOT', self.root), \
                mock.patch.object(DEVELOPMENT, 'component', side_effect=cancel), \
                contextlib.redirect_stderr(output):
            self.assertEqual(DEVELOPMENT.main(['app']), 128 + signal.SIGTERM)
        retained = Path(json.loads(output.getvalue())['evidence'])
        self.assertEqual((retained / 'partial.log').read_bytes(), b'before cancellation\xff')
        self.assertEqual(list((self.root / '.tmp').iterdir()), [])
        for number, handler in previous.items():
            self.assertEqual(signal.getsignal(number), handler)

    def test_unverified_process_cleanup_retains_owned_scratch(self):
        def fail(_unit, evidence):
            (evidence / 'cleanup-unverified.json').write_text(
                '{"pid":12345,"cleanup_verified":false}')
            (evidence / 'fixture-still-in-use').write_bytes(b'preserve')
            raise RuntimeError('injected process cleanup failure')

        output = io.StringIO()
        with mock.patch.object(DEVELOPMENT, 'ROOT', self.root), \
                mock.patch.object(DEVELOPMENT, 'component', side_effect=fail), \
                contextlib.redirect_stderr(output):
            self.assertEqual(DEVELOPMENT.main(['app']), 1)
        receipt = json.loads(output.getvalue())
        scratch = Path(receipt['scratch_retained_for_cleanup'])
        self.assertEqual(scratch.parent, self.root / '.tmp')
        self.assertEqual((scratch / 'fixture-still-in-use').read_bytes(), b'preserve')
        self.assertEqual(json.loads((Path(receipt['evidence']) /
                                    'cleanup-unverified.json').read_text())['pid'], 12345)


if __name__ == '__main__':
    unittest.main()
