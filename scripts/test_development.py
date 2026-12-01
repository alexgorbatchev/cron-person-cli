"""Native development entrypoints without compiling or installing real tools."""
import importlib.util
import os
from pathlib import Path
import stat
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location(
    'development', Path(__file__).with_name('development.py'))
DEVELOPMENT = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(DEVELOPMENT)


class NativeDevelopmentContracts(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix='cron-person-native-development-')
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def test_install_preserves_unrelated_files_and_executable_mode(self):
        source = self.root / 'source/cron-person'
        source.parent.mkdir()
        source.write_bytes(b'native executable fixture')
        source.chmod(0o755)
        directory = self.root / 'install'
        directory.mkdir()
        (directory / 'unrelated').write_bytes(b'keep')
        (directory / source.name).write_bytes(b'old executable')
        result = DEVELOPMENT.install(source, directory)
        self.assertEqual(result.read_bytes(), source.read_bytes())
        self.assertEqual(stat.S_IMODE(result.stat().st_mode), stat.S_IMODE(source.stat().st_mode))
        self.assertEqual((directory / 'unrelated').read_bytes(), b'keep')
        self.assertEqual(sorted(path.name for path in directory.iterdir()),
                         ['cron-person', 'unrelated'])

    def test_install_failure_preserves_previous_executable_and_removes_owned_temporary(self):
        directory = self.root / 'install'
        directory.mkdir()
        source = self.root / 'cron-person'
        source.write_bytes(b'new')
        destination = directory / source.name
        destination.write_bytes(b'old')
        with mock.patch.object(DEVELOPMENT.os, 'replace', side_effect=PermissionError('busy')):
            with self.assertRaises(PermissionError):
                DEVELOPMENT.install(source, directory)
        self.assertEqual(destination.read_bytes(), b'old')
        self.assertEqual(list(directory.iterdir()), [destination])

    def test_install_directory_preserves_go_install_precedence_without_executing_go(self):
        first, second = self.root / 'first', self.root / 'second'
        self.assertEqual(DEVELOPMENT.install_directory({'GOBIN': str(first), 'GOPATH': str(second)}), first)
        self.assertEqual(DEVELOPMENT.install_directory({'GOPATH': str(first) + os.pathsep + str(second)}),
                         first / 'bin')
        with mock.patch.object(DEVELOPMENT.Path, 'home', return_value=self.root):
            self.assertEqual(DEVELOPMENT.install_directory({}), self.root / 'go/bin')
        for environment in ({'GOBIN': 'relative'}, {'GOPATH': 'relative'}):
            with self.subTest(environment=environment), self.assertRaises(ValueError):
                DEVELOPMENT.install_directory(environment)

    def test_built_run_forwards_flags_and_agent_environment_to_native_executable(self):
        target = SimpleNamespace(executable='cron-person.exe')
        with mock.patch.object(DEVELOPMENT, 'ROOT', self.root), \
                mock.patch.object(DEVELOPMENT.rust_release, 'native_target', return_value=target), \
                mock.patch.object(DEVELOPMENT.os, 'chdir'), \
                mock.patch.object(DEVELOPMENT.os, 'execvpe') as execute, \
                mock.patch.dict(os.environ, {}, clear=True):
            self.assertEqual(DEVELOPMENT.main(['run', '--agent', '--built', 'app', '--',
                                               '--version', 'literal space']), 0)
        executable, arguments, environment = execute.call_args.args
        self.assertEqual(executable, str(self.root / 'bin/cron-person.exe'))
        self.assertEqual(arguments, [executable, '--version', 'literal space'])
        self.assertEqual(environment['AGENT'], '1')
        self.assertEqual(environment['GOROOT'], '')

    def test_bootstrap_builds_exact_qualified_source_and_passes_dotfiles_directory(self):
        with mock.patch.object(DEVELOPMENT, 'ROOT', self.root), \
                mock.patch.object(DEVELOPMENT.rust_release, 'selected_version', return_value='999.0.0-dev--1.2.3+abcd'), \
                mock.patch.object(DEVELOPMENT.rust_release, 'build_native') as build, \
                mock.patch.object(DEVELOPMENT.os, 'chdir'), \
                mock.patch.object(DEVELOPMENT.os, 'execvpe') as execute, \
                mock.patch.dict(os.environ, {}, clear=True):
            self.assertEqual(DEVELOPMENT.main(['bootstrap', str(self.root / 'dotfiles')]), 0)
        self.assertEqual(build.call_args.args,
                         ('999.0.0-dev--1.2.3+abcd', self.root / '.cache/rust-development',
                          self.root / 'bin/cron-person'))
        _, command, environment = execute.call_args.args
        self.assertEqual(command[-3:], ['dev-bootstrap', '--no-default-features', '--'])
        self.assertEqual(environment['dotfiles_dir'], str((self.root / 'dotfiles').resolve()))

    def test_verifier_runs_without_optional_github_cli_or_authentication(self):
        for outcome in (FileNotFoundError('gh'), subprocess.TimeoutExpired('gh', 15),
                        SimpleNamespace(returncode=1, stdout=b'')):
            with self.subTest(outcome=outcome), \
                    mock.patch.object(DEVELOPMENT.os, 'chdir'), \
                    mock.patch.object(DEVELOPMENT.os, 'execvpe') as execute, \
                    mock.patch.dict(os.environ, {}, clear=True), \
                    mock.patch.object(DEVELOPMENT.subprocess, 'run') as lookup:
                if isinstance(outcome, BaseException):
                    lookup.side_effect = outcome
                else:
                    lookup.return_value = outcome
                self.assertEqual(DEVELOPMENT.main(['run', 'verifier', '--', 'v1.2.3']), 0)
                _, command, environment = execute.call_args.args
                self.assertEqual(command[-3:], ['verify-release', '--', 'v1.2.3'])
                self.assertNotIn('GITHUB_TOKEN', environment)


if __name__ == '__main__':
    unittest.main()
