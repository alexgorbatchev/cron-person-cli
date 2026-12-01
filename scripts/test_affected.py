"""Selection contracts use real manifests and Git changes without running builds."""
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location('affected', Path(__file__).with_name('affected.py'))
AFFECTED = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(AFFECTED)


class SelectionTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix='cron-person-affected-')
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.write('rust/core-rs/Cargo.toml', '[package]\nname="core"\nversion="0.1.0"\n')
        self.write('rust/dashboard-rs/Cargo.toml',
                   '[package]\nname="dashboard"\nversion="0.1.0"\n'
                   '[dependencies]\ncore={path="../core-rs"}\n')
        self.write('rust/app/Cargo.toml', '[package]\nname="app"\nversion="0.1.0"\n'
                   '[dependencies]\ndashboard={path="../dashboard-rs"}\n')
        self.write('rust/verify-release-rs/Cargo.toml',
                   '[package]\nname="verifier"\nversion="0.1.0"\n')

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        return path

    def chosen(self, *names, scope=None):
        return set(AFFECTED.selection(self.root, names, scope))

    def test_frontend_and_server_layers_are_independent(self):
        self.assertEqual(self.chosen('web/components/TaskEditor.tsx'), {'web'})
        self.assertEqual(self.chosen('rust/dashboard-rs/src/api.rs'),
                         {'rust/dashboard-rs', 'rust/app'})
        self.assertEqual(self.chosen('rust/app/src/main.rs'), {'rust/app'})

    def test_shared_module_and_embedded_asset_select_consumers(self):
        self.assertEqual(self.chosen('rust/core-rs/src/lib.rs'),
                         {'rust/core-rs', 'rust/dashboard-rs', 'rust/app'})
        self.assertEqual(self.chosen('cmd/cron-person/dashboard-assets/deleted.js'),
                         {'rust/dashboard-rs', 'rust/app'})

    def test_target_and_dev_dependencies_participate(self):
        self.write('rust/verify-release-rs/Cargo.toml',
                   '[package]\nname="verifier"\nversion="0.1.0"\n'
                   '[target.\'cfg(windows)\'.dev-dependencies]\ncore={path="../core-rs"}\n')
        self.assertIn('rust/verify-release-rs', self.chosen('rust/core-rs/src/lib.rs'))

    def test_literal_compile_fixture_and_declared_original_inputs(self):
        self.write('rust/core-rs/src/lib.rs',
                   'const FIXTURE: &str = include_str!("../../reference/deleted.jsonl");\n')
        self.write('rust/core-rs/source-attribution.json',
                   json.dumps({'files': [{'path': 'internal/core/core.go'}]}))
        self.assertEqual(self.chosen('rust/reference/deleted.jsonl'),
                         {'rust/core-rs', 'rust/dashboard-rs', 'rust/app', 'rust/reference'})
        self.assertEqual(self.chosen('internal/core/core.go'),
                         {'rust/core-rs', 'rust/dashboard-rs', 'rust/app', 'go-reference'})
        self.assertEqual(self.chosen('rust/reference/test_controller.py'), {'rust/reference'})

    def test_frozen_cases_unknown_native_input_and_scope(self):
        self.assertEqual(self.chosen('rust/app-cases/old.stdout'), {'rust/app'})
        self.assertEqual(self.chosen('rust/new-policy.toml'),
                         set(AFFECTED.cargo_graph(self.root)))
        self.assertEqual(self.chosen('rust/core-rs/src/lib.rs', scope='rust/app'), {'rust/app'})
        with self.assertRaises(ValueError):
            self.chosen('web/index.html', scope='unknown')

    def test_docs_only_are_empty_but_packaging_documents_are_inputs(self):
        self.assertEqual(self.chosen('docs/design.md'), set())
        self.assertEqual(self.chosen('README.md'), {'scripts'})
        self.assertEqual(self.chosen('skills/cron-person/SKILL.md'), {'go-reference', 'rust/app'})

    def test_outside_paths_and_missing_local_packages_fail(self):
        for name in ('../web/main.tsx', '/outside/src.rs'):
            with self.subTest(name=name), self.assertRaises(ValueError):
                self.chosen(name)
        self.write('rust/app/Cargo.toml', '[dependencies]\nmissing={path="../missing-rs"}\n')
        with self.assertRaisesRegex(ValueError, 'no test module'):
            self.chosen('rust/app/src/main.rs')

    def test_git_retains_deleted_and_renamed_inputs_and_new_source(self):
        def git(*args):
            return subprocess.check_output(['git', *args], cwd=self.root, stderr=subprocess.PIPE,
                                           timeout=15).decode().strip()
        git('init', '-q')
        git('config', 'user.name', 'Selection test')
        git('config', 'user.email', 'test@example.invalid')
        self.write('web/old.tsx', 'old\n')
        self.write('rust/core-rs/src/deleted.rs', 'old\n')
        git('add', '.')
        git('commit', '-qm', 'baseline')
        base = git('rev-parse', 'HEAD')
        (self.root / 'web/old.tsx').rename(self.root / 'web/new.tsx')
        (self.root / 'rust/core-rs/src/deleted.rs').unlink()
        self.write('web/untracked.tsx', 'new\n')
        self.assertEqual(AFFECTED.changed_paths(self.root, base), [
            'rust/core-rs/src/deleted.rs', 'web/new.tsx', 'web/old.tsx', 'web/untracked.tsx'])


if __name__ == '__main__':
    unittest.main()
