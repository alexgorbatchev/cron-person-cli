"""Capacity entrypoint failure visibility and invocation ownership."""
import contextlib
import io
import json
from pathlib import Path
import signal
import tempfile
import unittest
from unittest import mock

import capacity


class CapacityCommand(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix='capacity-command-contract-')
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.patch = mock.patch.object(capacity, 'ROOT', self.root)
        self.patch.start()
        self.addCleanup(self.patch.stop)

    def test_failure_preserves_partial_evidence_and_removes_only_owned_build(self):
        unrelated = self.root / '.tmp/other-build'
        unrelated.mkdir(parents=True)
        (unrelated / 'keep').write_bytes(b'other invocation')

        def fail(evidence, work):
            (work / 'candidate').write_bytes(b'owned build')
            (evidence / 'partial.log').write_bytes(b'actual partial output\xff')
            raise RuntimeError('build failed before measurement')

        output = io.StringIO()
        with mock.patch.object(capacity, 'qualify', side_effect=fail), \
                contextlib.redirect_stderr(output):
            self.assertEqual(capacity.main([]), 1)
        receipt = json.loads(output.getvalue())
        evidence = Path(receipt['evidence'])
        self.assertFalse(receipt['complete'])
        self.assertEqual((evidence / 'partial.log').read_bytes(), b'actual partial output\xff')
        self.assertEqual(json.loads((evidence / 'incomplete.json').read_text()), receipt)
        self.assertEqual(list((self.root / '.tmp').iterdir()), [unrelated])
        self.assertEqual((unrelated / 'keep').read_bytes(), b'other invocation')

    def test_sigterm_retains_evidence_and_restores_signal_handlers(self):
        previous = signal.getsignal(signal.SIGTERM)

        def cancel(evidence, work):
            (evidence / 'partial.log').write_bytes(b'measurement started')
            signal.raise_signal(signal.SIGTERM)

        with mock.patch.object(capacity, 'qualify', side_effect=cancel), \
                contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(capacity.main([]), 128 + signal.SIGTERM)
        self.assertEqual(signal.getsignal(signal.SIGTERM), previous)
        self.assertEqual(list((self.root / '.tmp').iterdir()), [])
        evidence, = (self.root / '.state').iterdir()
        self.assertIn('cancelled by signal', (evidence / 'incomplete.json').read_text())

    def test_incomplete_measurement_cannot_exit_successfully(self):
        with mock.patch.object(capacity, 'qualify', return_value={'complete': False}), \
                contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(capacity.main([]), 1)

    def test_uncertain_process_cleanup_preserves_owned_build_path(self):
        def fail(evidence, work):
            (work / 'candidate').write_bytes(b'needs cleanup')
            (evidence / 'cleanup-unverified.json').write_text('{}')
            raise RuntimeError('child cleanup failed')

        with mock.patch.object(capacity, 'qualify', side_effect=fail), \
                contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(capacity.main([]), 1)
        evidence, = (self.root / '.state').iterdir()
        receipt = json.loads((evidence / 'incomplete.json').read_text())
        self.assertEqual(Path(receipt['scratch_retained_for_cleanup']).parent, self.root / '.tmp')
        self.assertEqual((Path(receipt['scratch_retained_for_cleanup']) / 'candidate').read_bytes(),
                         b'needs cleanup')

    def test_evidence_reuse_cannot_overwrite_a_previous_measurement(self):
        destination = self.root / '.state/prior'
        destination.mkdir(parents=True)
        (destination / 'keep').write_bytes(b'previous measurement')
        with mock.patch.object(capacity, 'qualify') as qualify:
            with self.assertRaises(FileExistsError):
                capacity.main(['--evidence', str(destination)])
            qualify.assert_not_called()
        self.assertEqual((destination / 'keep').read_bytes(), b'previous measurement')


if __name__ == '__main__':
    unittest.main()
