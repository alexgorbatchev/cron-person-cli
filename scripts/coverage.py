"""Run the existing strict Linux coverage gates and their genuine consumers.

Requires the pinned native compiler, LLVM tools, cached dependencies and the
qualified replay tool with its adjacent provenance for application/HTTP replay.
Each Rust package keeps its existing 90% production line and function thresholds;
the original Go reference retains its race-enabled per-package statement gate.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import signal
import sys
import tempfile
import time

import development_tests
import rust_release

ROOT = Path(__file__).resolve().parents[1]
LIBRARIES = ('display', 'filelock', 'hook', 'crontab', 'bootstrap', 'cronrc',
             'config', 'history', 'store', 'runner', 'hook-export', 'crontab-sync')
PACKAGES = (*LIBRARIES, 'app', 'dashboard', 'verifier', 'go')


class Coverage:
    def __init__(self, evidence, tool):
        self.state, self.tool = evidence, tool
        self.env = dict(os.environ)
        self.commands, self.phases = [], []
        self.env.update(CARGO_NET_OFFLINE='true', GOPROXY='off')
        for key in ('GOROOT', 'GOOS', 'GOARCH', 'GOFLAGS', 'GOEXPERIMENT',
                    'GOTMPDIR', 'TMPDIR', 'TMP', 'TEMP', 'RUSTC_WRAPPER',
                    'RUSTC_WORKSPACE_WRAPPER', 'LLVM_PROFILE_FILE'):
            self.env.pop(key, None)

    def command(self, name, argv, env=None, timeout=3600):
        started = time.monotonic()
        stdout, stderr, status = b'', b'', 0
        try:
            result = rust_release.run_owned(list(map(str, argv)), env=env or self.env,
                                           timeout=timeout, capture=True, cleanup_success=True)
            stdout, stderr = result.stdout, result.stderr
            return stdout
        except BaseException as error:
            stdout = getattr(error, 'stdout', b'') or b''
            stderr = getattr(error, 'stderr', b'') or b''
            status = getattr(error, 'returncode', None) or 1
            raise
        finally:
            (self.state / (name + '.stdout.log')).write_bytes(stdout)
            (self.state / (name + '.stderr.log')).write_bytes(stderr)
            self.commands.append({'name': name, 'argv': list(map(str, argv)),
                                  'status': status, 'seconds': time.monotonic() - started})

    def reference_environment(self, run):
        # Keep controller-specific fixture paths and missing-fallback guards.
        for key in ('PATH', 'GOTOOLCHAIN', 'GOENV'):
            run.env[key] = self.env[key]

    def package(self, unit):
        evidence = self.state / unit
        if unit in LIBRARIES:
            module = development_tests.load('coverage_linux', 'linux-qualification.py')
            qualification = module.Qualification(argparse.Namespace(
                unit=unit, evidence=evidence, tool=None))
            self.reference_environment(qualification.run)
            qualification.prepare()
            qualification.coverage()
            retired = []
            for name in ('reference', 'go-main', 'go-probe', 'fixture-driver',
                         'history-native', 'runner-native', 'sync-native'):
                path = evidence / name
                if path.is_symlink():
                    raise ValueError(f'owned fixture became a symlink: {path}')
                if path.is_file():
                    with path.open('rb') as stream:
                        checksum = hashlib.file_digest(stream, 'sha256').hexdigest()
                    retired.append({'name': name, 'sha256': checksum, 'bytes': path.stat().st_size})
                    path.unlink()
            (evidence / 'completed-fixture-cleanup.json').write_text(json.dumps(retired, indent=2) + '\n')
            return
        if unit in ('app', 'dashboard'):
            module = development_tests.load('coverage_' + unit, {
                'app': 'application-coverage.py', 'dashboard': 'dashboard-qualification.py'}[unit])
            qualification = module.Qualification(evidence, self.tool)
            self.reference_environment(qualification.run)
            failures = qualification.qualify()
        elif unit == 'verifier':
            module = development_tests.load('coverage_verifier', 'verifier-coverage.py')
            # Verifier constructors read their environment at creation time.
            previous = {key: os.environ.get(key) for key in ('PATH', 'GOTOOLCHAIN', 'GOENV')}
            try:
                os.environ.update({key: self.env[key] for key in previous})
                failures = module.qualify(evidence)
            finally:
                for key, value in previous.items():
                    if value is None:
                        os.environ.pop(key, None)
                    else:
                        os.environ[key] = value
        else:
            self.command('original-go-race-coverage', ['bash', 'scripts/check-coverage.sh'])
            return
        if failures:
            raise ValueError(f'{unit}: {len(failures)} failed checks; see package evidence')

    def measure(self, units):
        development_tests.pin_reference(self)
        for unit in units:
            started = time.monotonic()
            phase = {'unit': unit, 'passed': False}
            try:
                self.package(unit)
                phase['passed'] = True
            except BaseException as error:
                phase['error'] = rust_release.failure_message(error)
                if not isinstance(error, Exception):
                    raise
            finally:
                phase['seconds'] = time.monotonic() - started
                self.phases.append(phase)
                print(json.dumps(phase), flush=True)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--unit', choices=('all', *PACKAGES, 'go-timezone'), default='all')
    parser.add_argument('--tool', type=Path, default=os.environ.get('RUST_ANYTHING_TOOL'))
    parser.add_argument('--evidence', type=Path)
    args = parser.parse_args(argv)
    if platform.system() != 'Linux' or platform.machine().lower() not in ('x86_64', 'amd64'):
        parser.error('these coverage controllers require native Linux x64; use the hosted coverage workflow')
    units = PACKAGES if args.unit == 'all' else (('verifier',) if args.unit == 'go-timezone' else (args.unit,))
    if {'app', 'dashboard'} & set(units) and (args.tool is None or not args.tool.is_file()):
        parser.error('--tool or RUST_ANYTHING_TOOL must name the qualified replay tool with adjacent provenance')
    state = ROOT / '.state'
    state.mkdir(exist_ok=True)
    if args.evidence is None:
        evidence = Path(tempfile.mkdtemp(prefix='coverage-', dir=state))
    else:
        evidence = args.evidence.resolve()
        if not evidence.is_relative_to(state.resolve()):
            parser.error('--evidence must be a new directory under .state')
        evidence.mkdir(parents=True, exist_ok=False)
    coverage = Coverage(evidence, args.tool.resolve() if args.tool else None)
    cancelled, failure, previous = None, None, {}

    def cancel(number, _frame):
        for item in previous:
            signal.signal(item, signal.SIG_IGN)
        raise rust_release.CommandCancelled(number)

    try:
        for number in (signal.SIGINT, signal.SIGTERM):
            previous[number] = signal.signal(number, cancel)
        coverage.measure(units)
    except (Exception, rust_release.CommandCancelled) as error:
        failure = rust_release.failure_message(error)
        if isinstance(error, rust_release.CommandCancelled):
            cancelled = error.number
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)
        complete = failure is None and len(coverage.phases) == len(units) and all(
            phase['passed'] for phase in coverage.phases)
        (evidence / 'result.json').write_text(json.dumps({
            'complete': complete, 'units': units, 'error': failure,
            'phases': coverage.phases, 'commands': coverage.commands,
            'limits': 'Linux x64 production line/function gates; verifier also covers shared Go timezone; '
                      'Go reference race/statement gate; platform exclusions remain explicit in each controller',
        }, indent=2) + '\n')
    print(json.dumps({'complete': complete, 'evidence': str(evidence / 'result.json')}))
    return 128 + cancelled if cancelled else int(not complete)


if __name__ == '__main__':
    raise SystemExit(main())
