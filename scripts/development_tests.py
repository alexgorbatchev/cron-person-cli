"""Run native package tests with explicit, invocation-owned original Go oracles."""
from __future__ import annotations

import argparse
import importlib.util
import json
import os
from pathlib import Path
import shutil
import signal
import sys
import tempfile

import rust_release

ROOT = Path(__file__).resolve().parents[1]


def load(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / 'rust/reference' / filename)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


def native_arguments(target, evidence):
    return argparse.Namespace(evidence=evidence, target=target.triple,
                              goos=target.goos, goarch=target.goarch,
                              runner_arch={'amd64': 'X64', 'arm64': 'ARM64'}[target.goarch])


def pin_reference(run):
    for name in ('GOROOT', 'GOOS', 'GOARCH', 'GOFLAGS', 'GOEXPERIMENT'):
        run.env.pop(name, None)
    environment = dict(run.env, GOTOOLCHAIN='auto', GOENV='off')
    root = Path(run.command('select-reference-toolchain', ['go', 'env', 'GOROOT'], env=environment)
                .decode().strip())
    executable = root / 'bin' / ('go.exe' if os.name == 'nt' else 'go')
    if not root.is_absolute() or not executable.is_file():
        raise ValueError('the selected reference compiler has no absolute executable path')
    run.env['PATH'] = str(executable.parent) + os.pathsep + run.env.get('PATH', '')
    run.env['GOTOOLCHAIN'] = 'local'
    run.env['GOENV'] = 'off'
    run.env.pop('GOROOT', None)


def app_tests(run, app, history, target):
    app.configure(run)
    reference = run.state / ('cron-person-go-reference.exe' if os.name == 'nt'
                             else 'cron-person-go-reference')
    run.env['CRON_PERSON_TEST_GO_REFERENCE'] = str(reference)
    run.command('build-native-go-reference', [
        'go', 'build', '-o', reference, './cmd/cron-person'], timeout=900)
    history.oracle(run.command, run.env, run.state)
    run.command('app-native-tests', app.cargo('test', target.triple), timeout=1200)
    for name in ('help', 'help_parser', 'completion'):
        run.command('fresh-go-' + name, app.cargo('test', target.triple,
                    '--test', name, '--', '--ignored'), timeout=600)


def component(unit, evidence):
    native = load('development_native_ci', 'native-ci.py')
    history = load('development_history_build', 'history-build.py')
    target = rust_release.native_target()
    class DevelopmentRun(native.Run):
        def stop(self, child):
            try:
                super().stop(child)
            except BaseException:
                (self.state / 'cleanup-unverified.json').write_text(
                    json.dumps({'pid': child.pid, 'cleanup_verified': False}))
                raise

    run = DevelopmentRun(native_arguments(target, evidence))
    pin_reference(run)
    run.identity()
    history.capture(run.command, run.env)
    if unit in native.UNITS:
        if unit == 'bootstrap':
            run.prepare()
        for mode in ('default', 'plain'):
            run.tests(unit, mode)
        return
    if unit == 'app':
        app = load('development_application_native', 'application-native.py')
        # The shared bounded command recorder has the same command interface.
        # Its evidence directory is unique and owns both external Go executables.
        app_tests(run, app, history, target)
        return
    directory = {'verifier': 'verify-release-rs', 'dashboard': 'dashboard-rs',
                 'go-timezone': 'go-timezone-rs'}[unit]
    command = ['cargo', 'test', '--manifest-path', f'rust/{directory}/Cargo.toml',
               '--locked', '--offline', '--target', target.triple]
    if unit == 'verifier':
        command += ['--features', 'characterization']
    run.command(unit + '-tests', command, timeout=1200)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('unit', choices=(
        'app', 'verifier', 'bootstrap', 'display', 'filelock', 'hook', 'crontab',
        'cronrc', 'config', 'history', 'store', 'runner', 'hook-export',
        'crontab-sync', 'dashboard', 'go-timezone'))
    args = parser.parse_args(argv)
    scratch_root = ROOT / '.tmp'
    scratch_root.mkdir(exist_ok=True)
    evidence = Path(tempfile.mkdtemp(prefix='development-tests-', dir=scratch_root))
    previous = {}

    def cancel(number, _frame):
        # Let the existing command recorder finish its bounded process cleanup.
        # Repeated cancellation must not interrupt escalation or evidence writes.
        for item in previous:
            signal.signal(item, signal.SIG_IGN)
        raise rust_release.CommandCancelled(number)

    try:
        for number in (signal.SIGTERM, signal.SIGINT):
            previous[number] = signal.signal(number, cancel)
        component(args.unit, evidence)
    except (Exception, rust_release.CommandCancelled) as error:
        retained = ROOT / '.state' / evidence.name
        retained.mkdir(parents=True, exist_ok=False)
        for path in evidence.iterdir():
            if path.is_file() and path.suffix in ('.log', '.json', '.jsonl'):
                shutil.copyfile(path, retained / path.name)
        report = {'failed': args.unit, 'error': str(error), 'evidence': str(retained)}
        if (evidence / 'cleanup-unverified.json').exists():
            report['scratch_retained_for_cleanup'] = str(evidence)
        print(json.dumps(report), file=sys.stderr)
        return 128 + error.number if isinstance(error, rust_release.CommandCancelled) else 1
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)
        if not (evidence / 'cleanup-unverified.json').exists():
            shutil.rmtree(evidence)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
