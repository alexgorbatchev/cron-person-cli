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
    def test_removes_go_and_bun_while_preserving_colocated_native_tools(self):
        with tempfile.TemporaryDirectory(prefix='cron-person-build-path-') as temporary:
            root = Path(temporary)
            directories = [root / name for name in ('go', 'bun', 'another-go', 'native')]
            for directory in directories:
                directory.mkdir()
            for directory, name in zip(directories, ('go', 'bun.exe', 'go.exe', 'cargo')):
                (directory / name).write_bytes(b'fixture')
            linker = directories[0] / 'cc'
            linker.write_bytes(b'actual colocated native tool')
            original = {'PATH': os.pathsep.join(map(str, directories)),
                        'GOROOT': 'must not discover Go', 'CARGO_TARGET_DIR': 'keep-cache'}
            isolated = root / 'isolated'
            result = PROOF.native_environment(original, isolated)
            paths = result['PATH'].split(os.pathsep)
            self.assertEqual(paths[-1], str(directories[-1]))
            self.assertEqual((Path(paths[0]) / 'cc').read_bytes(), linker.read_bytes())
            self.assertEqual(linker.read_bytes(), b'actual colocated native tool')
            for path in paths:
                for name in ('go', 'go.exe', 'bun', 'bun.exe'):
                    self.assertFalse((Path(path) / name).exists())
            self.assertEqual(result['GOROOT'], '')
            self.assertEqual(result['CARGO_TARGET_DIR'], 'keep-cache')
            self.assertEqual(original['GOROOT'], 'must not discover Go')

    def test_empty_path_does_not_reintroduce_the_current_directory(self):
        with self.assertRaisesRegex(ValueError, 'no native tool directories'):
            PROOF.native_environment({'PATH': os.pathsep * 2}, Path('unused'))


if __name__ == '__main__':
    unittest.main()
