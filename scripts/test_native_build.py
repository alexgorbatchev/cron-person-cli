"""Check PATH isolation without executing or downloading language toolchains."""
import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    'prove_native_build', Path(__file__).with_name('prove_native_build.py'))
PROOF = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PROOF)


class NativeBuildIsolation(unittest.TestCase):
    def test_removes_every_go_and_bun_directory_and_preserves_other_tools(self):
        with tempfile.TemporaryDirectory(prefix='cron-person-build-path-') as temporary:
            root = Path(temporary)
            directories = [root / name for name in ('go', 'bun', 'another-go', 'native')]
            for directory in directories:
                directory.mkdir()
            for directory, name in zip(directories, ('go', 'bun.exe', 'go.exe', 'cargo')):
                (directory / name).write_bytes(b'fixture')
            original = {'PATH': os.pathsep.join(map(str, directories)),
                        'GOROOT': 'must not discover Go', 'CARGO_TARGET_DIR': 'keep-cache'}
            result = PROOF.native_environment(original)
            self.assertEqual(result['PATH'], str(directories[-1]))
            self.assertEqual(result['GOROOT'], '')
            self.assertEqual(result['CARGO_TARGET_DIR'], 'keep-cache')
            self.assertEqual(original['GOROOT'], 'must not discover Go')

    def test_empty_path_does_not_reintroduce_the_current_directory(self):
        with self.assertRaisesRegex(ValueError, 'no native tool directories'):
            PROOF.native_environment({'PATH': os.pathsep * 2})


if __name__ == '__main__':
    unittest.main()
