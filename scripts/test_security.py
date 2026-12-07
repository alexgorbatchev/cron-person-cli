"""Security command contracts without network access or native tool execution."""
import contextlib
import io
import json
from pathlib import Path
import signal
import subprocess
import tempfile
import unittest
from unittest import mock

import security


class NativeSecurityCommand(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix='native-security-contract-')
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.patch = mock.patch.object(security, 'ROOT', self.root)
        self.patch.start()
        self.addCleanup(self.patch.stop)
        for name in ('app', 'library-rs'):
            directory = self.root / 'rust' / name
            directory.mkdir(parents=True)
            (directory / 'Cargo.toml').write_text('[package]\n')
            (directory / 'Cargo.lock').write_text('version = 4\n')

    def test_each_manifest_requires_an_existing_lockfile(self):
        (self.root / 'rust/library-rs/Cargo.lock').unlink()
        with self.assertRaisesRegex(ValueError, 'every native crate'):
            security.lockfiles(self.root)

    def run_audit(self, callback):
        evidence = self.root / '.state/proof'
        evidence.mkdir(parents=True)
        audit = security.Audit(evidence)
        with mock.patch.object(security.rust_release, 'run_owned', side_effect=callback):
            result = audit.scan()
        return audit, result

    def success(self, argv, **_options):
        output = (b'cargo-audit-audit 0.23.0\n' if argv[1:3] == ['audit', '--version'] else
                  b'a' * 40 + b'\n' if argv[0] == 'git' else b'{"vulnerabilities":{}}\n')
        return subprocess.CompletedProcess(argv, 0, output, b'')

    def test_one_fresh_database_and_all_lockfiles_without_target_filtering(self):
        calls = []

        def command(argv, **options):
            calls.append(argv)
            return self.success(argv, **options)

        audit, result = self.run_audit(command)
        self.assertFalse(audit.failures)
        self.assertEqual(set(result['lockfiles']), {'rust/app/Cargo.lock', 'rust/library-rs/Cargo.lock'})
        self.assertEqual(result['database_revision'], 'a' * 40)
        scans = [argv for argv in calls if '--file' in argv]
        self.assertEqual(len(scans), 2)
        self.assertNotIn('--no-fetch', scans[0])
        self.assertIn('--no-fetch', scans[1])
        for manifest, argv in zip(('app', 'library-rs'), scans, strict=True):
            fetch = ['cargo', 'fetch', '--locked', '--manifest-path',
                     str(self.root / 'rust' / manifest / 'Cargo.toml')]
            self.assertLess(calls.index(fetch), calls.index(argv))
            self.assertFalse({'--ignore', '--stale', '--target-os', '--target-arch'} & set(argv))

    def test_vulnerability_failure_keeps_actual_report_and_scans_other_crates(self):
        scans = []

        def command(argv, **options):
            if '--file' in argv:
                scans.append(argv)
                if len(scans) == 1:
                    raise subprocess.CalledProcessError(1, argv, b'{"vulnerability":"actual"}', b'found')
            return self.success(argv, **options)

        audit, _result = self.run_audit(command)
        self.assertEqual(len(scans), 2)
        self.assertEqual(audit.failures[0]['name'], 'audit-app')
        self.assertEqual((audit.evidence / 'audit-app.stdout.log').read_bytes(),
                         b'{"vulnerability":"actual"}')
        failed, = (command for command in audit.commands if command['status'])
        self.assertEqual(failed['name'], 'audit-app')
        self.assertEqual(failed['status'], 1)

    def test_lockfile_change_is_a_failed_scan(self):
        def command(argv, **options):
            if argv[0] == 'git':
                (self.root / 'rust/app/Cargo.lock').write_text('changed')
            return self.success(argv, **options)

        with self.assertRaisesRegex(ValueError, 'lockfile changed'):
            self.run_audit(command)

    def test_wrong_scanner_version_prevents_audit(self):
        def command(argv, **_options):
            self.assertEqual(argv, ['cargo', 'audit', '--version'])
            return subprocess.CompletedProcess(argv, 0, b'cargo-audit-audit 0.22.0\n', b'')

        with self.assertRaisesRegex(ValueError, 'pinned scanner'):
            self.run_audit(command)

    def test_cancellation_is_retained_and_has_a_failing_exit_status(self):
        with mock.patch.object(security.Audit, 'scan',
                               side_effect=security.rust_release.CommandCancelled(signal.SIGTERM)), \
                contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(security.main([]), 128 + signal.SIGTERM)
        evidence, = (self.root / '.state').iterdir()
        report = json.loads((evidence / 'result.json').read_text())
        self.assertFalse(report['complete'])
        self.assertIn('cancelled by signal', report['failures'][0]['error'])

    def test_existing_evidence_is_preserved(self):
        evidence = self.root / '.state/prior'
        evidence.mkdir(parents=True)
        (evidence / 'keep').write_bytes(b'prior report')
        with self.assertRaises(FileExistsError):
            security.main(['--evidence', str(evidence)])
        self.assertEqual((evidence / 'keep').read_bytes(), b'prior report')


if __name__ == '__main__':
    unittest.main()
