"""Select independent test layers from local Cargo paths and explicit inputs."""
from __future__ import annotations

import argparse
import importlib.util
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
MODULES = {
    'rust/app': 'app', 'rust/verify-release-rs': 'verifier',
    'rust/bootstrap-rs': 'bootstrap',
}
EXTERNAL = {
    'rust/app-cases/': {'rust/app'},
    'cmd/cron-person/dashboard-assets/': {'rust/dashboard-rs'},
    'skills/cron-person/SKILL.md': {'rust/app'},
    '.goreleaser.yml': {'rust/verify-release-rs', 'scripts'},
    'README.md': {'scripts'},
    'LICENSE': {'scripts'},
    '.github/go-reference.Dockerfile': {'go-reference'},
}
EXECUTION_INPUTS = {
    'scripts/development.py', 'scripts/development_tests.py', 'scripts/rust_release.py',
    'scripts/prove_native_build.py', 'scripts/coverage.py', 'scripts/affected.py',
    'scripts/justfile',
}
LIBRARIES = ('display', 'filelock', 'hook', 'crontab', 'bootstrap', 'cronrc',
             'config', 'history', 'store', 'runner', 'hook-export', 'crontab-sync')


def external_inputs(root, graph):
    """Find literal compile/fixture inputs and declared original-source inputs."""
    inputs = {name: set(packages) for name, packages in EXTERNAL.items()}
    for package in graph:
        directory = root / package
        attribution = directory / 'source-attribution.json'
        if attribution.is_file():
            data = json.loads(attribution.read_text())
            for item in data.get('files', []):
                inputs.setdefault(item['path'], set()).add(package)
        for folder in ('src', 'tests', 'examples'):
            for source in (directory / folder).rglob('*.rs'):
                if 'target' in source.relative_to(directory).parts:
                    continue
                for literal in re.findall(r'"([^"\n\\]{1,512})"', source.read_text()):
                    # Literal input discovery deliberately over-selects comments
                    # rather than missing a real include or runtime fixture.
                    for base in (source.parent, directory, root):
                        try:
                            name = (base / literal).resolve().relative_to(root.resolve()).as_posix()
                        except (ValueError, OSError):
                            continue
                        if name.startswith(('rust/reference/', 'cmd/cron-person/dashboard-assets/')):
                            inputs.setdefault(name.rstrip('/'), set()).add(package)
    return inputs


def cargo_graph(root):
    """Include target and dev dependencies; do not resolve or execute Cargo."""
    graph = {}
    for manifest in sorted((root / 'rust').glob('*/Cargo.toml')):
        package = manifest.parent.relative_to(root).as_posix()
        content = tomllib.loads(manifest.read_text())
        dependencies = set()

        def visit(table):
            for key, value in table.items():
                if key.endswith('dependencies') and isinstance(value, dict):
                    for dependency in value.values():
                        if isinstance(dependency, dict) and 'path' in dependency:
                            path = (manifest.parent / dependency['path']).resolve()
                            dependencies.add(path.relative_to(root.resolve()).as_posix())
                elif isinstance(value, dict):
                    visit(value)

        visit(content)
        graph[package] = dependencies
    missing = set().union(*graph.values()) - graph.keys() if graph else set()
    if missing:
        raise ValueError(f'local Cargo dependency has no test module: {sorted(missing)}')
    return graph


def closure(package, graph):
    result, pending = set(), [package]
    while pending:
        item = pending.pop()
        if item not in result:
            result.add(item)
            pending.extend(graph[item])
    return result


def selection(root, changed, scope=None):
    graph = cargo_graph(root)
    inputs = external_inputs(root, graph)
    selected = {}

    def add(package, reason):
        selected.setdefault(package, set()).add(reason)

    def consumers(owner, reason):
        if owner not in graph:
            return
        for package in graph:
            if owner in closure(package, graph):
                add(package, reason)

    for name in changed:
        path = PurePosixPath(name)
        if path.is_absolute() or '..' in path.parts:
            raise ValueError(f'changed path is outside the repository: {name!r}')
        for dependency, owners in inputs.items():
            if name == dependency.rstrip('/') or name.startswith(dependency.rstrip('/') + '/'):
                for package in owners:
                    if package in graph:
                        consumers(package, f'{name}: external input for {package}')
                    else:
                        add(package, f'{name}: external tooling input')
        owner = next((p for p in graph if name == p or name.startswith(p + '/')), None)
        if owner:
            consumers(owner, f'{name}: Cargo dependency {owner}')
        elif name.startswith('web/'):
            add('web', f'{name}: frontend source/configuration')
        elif name.startswith('scripts/'):
            add('scripts', f'{name}: build/release tooling')
            if name in EXECUTION_INPUTS:
                for package in graph:
                    add(package, f'{name}: shared native execution controller')
        elif name.startswith(('cmd/cron-person/dashboard-assets/', 'rust/app-cases/')):
            add('rust/app', f'{name}: embedded content or frozen CLI fixture')
            if name.startswith('cmd/'):
                add('rust/dashboard-rs', f'{name}: embedded dashboard content')
        elif name.startswith('rust/reference/'):
            add('rust/reference', f'{name}: migration controller/reference input')
            if path.suffix == '.py' and not path.name.startswith('test_'):
                # These controllers dynamically load sibling modules. Their
                # execution graph is separate from the Cargo dependency graph.
                for package in graph:
                    add(package, f'{name}: native qualification controller')
        elif name in ('go.mod', 'go.sum', '.testcoverage.yml') or name.endswith('.go'):
            add('go-reference', f'{name}: original Go implementation or test input')
        elif name == 'skills/cron-person/SKILL.md':
            add('go-reference', f'{name}: command/flag documentation fixture')
        elif name == 'justfile' or path.name == 'rust-toolchain.toml' or name.startswith('.github/workflows/'):
            for package in graph:
                add(package, f'{name}: shared execution/toolchain configuration')
            for package in ('scripts', 'web', 'rust/reference', 'go-reference'):
                add(package, f'{name}: shared execution configuration')
        elif name.startswith('rust/') and path.suffix not in ('.md', '.svg', '.png'):
            for package in graph:
                add(package, f'{name}: unclassified native input; conservative native scope')
    if scope:
        if scope not in {*graph, 'scripts', 'web', 'rust/reference', 'go-reference'}:
            raise ValueError(f'unknown test scope {scope!r}')
        selected = {key: value for key, value in selected.items() if key == scope}
    return {key: sorted(value) for key, value in sorted(selected.items())}


def changed_paths(root, base):
    if not base:
        base = subprocess.check_output(
            ['git', 'merge-base', 'HEAD', 'origin/main'], cwd=root, timeout=15).decode().strip()
    if base.startswith('-'):
        raise ValueError('base must be a Git revision')
    subprocess.run(['git', 'rev-parse', '--verify', base + '^{commit}'], cwd=root,
                   check=True, capture_output=True, timeout=15)
    raw = subprocess.check_output(
        ['git', 'diff', '--name-only', '--no-renames', '-z', base, '--'], cwd=root, timeout=15)
    # --no-renames retains both sides of renames, including deleted inputs.
    untracked = subprocess.check_output(
        ['git', 'ls-files', '--others', '--exclude-standard', '-z'], cwd=root, timeout=15)
    return sorted({name.decode('utf-8', 'surrogateescape')
                   for name in (raw + untracked).split(b'\0') if name})


def command(package):
    if package.startswith('rust/') and package != 'rust/reference':
        module = MODULES.get(package, package.removeprefix('rust/').removesuffix('-rs'))
        return ['just', 'rust', module, 'test']
    return {'web': ['just', 'web', 'test'], 'scripts': ['just', 'scripts', 'test'],
            'rust/reference': ['just', 'rust', 'reference', 'test'],
            'go-reference': ['just', 'test-go-reference']}[package]


def ci_outputs(chosen):
    units = [MODULES.get(package, package.removeprefix('rust/').removesuffix('-rs'))
             for package in chosen if package.startswith('rust/') and package != 'rust/reference']
    libraries = [unit for unit in units if unit in LIBRARIES]
    return {
        'units': json.dumps(units, separators=(',', ':')),
        'libraries': json.dumps(libraries, separators=(',', ':')),
        'native': bool(units), 'library_coverage': bool(libraries),
        'app': 'app' in units, 'dashboard': 'dashboard' in units,
        'verifier': bool({'verifier', 'go-timezone'} & set(units)),
        'scripts': 'scripts' in chosen, 'reference': 'rust/reference' in chosen,
        'web': 'web' in chosen, 'go_reference': 'go-reference' in chosen,
        'security': bool(units) or 'go-reference' in chosen,
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base', default='')
    parser.add_argument('--scope')
    parser.add_argument('--list', action='store_true')
    parser.add_argument('--all', action='store_true', help='select every package and reference layer')
    parser.add_argument('--github-output', type=Path)
    args = parser.parse_args(argv)
    changed = ['justfile'] if args.all else changed_paths(ROOT, args.base)
    chosen = selection(ROOT, changed, args.scope)
    print(json.dumps({'selection': chosen}, indent=2), flush=True)
    if args.github_output:
        with args.github_output.open('a') as stream:
            for key, value in ci_outputs(chosen).items():
                stream.write(f'{key}={str(value).lower() if isinstance(value, bool) else value}\n')
    if args.list:
        return 0
    if not chosen:
        print('No tests affected by changed transitive inputs.')
    spec = importlib.util.spec_from_file_location('rust_release', ROOT / 'scripts/rust_release.py')
    release = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = release
    spec.loader.exec_module(release)
    for package in chosen:
        release.run_owned(command(package), env=dict(os.environ), timeout=3600)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
