"""Build optimized candidates and measure the original paired capacity workloads."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import shutil
import signal
import sys
import tempfile

import development_tests
import rust_release

ROOT = Path(__file__).resolve().parents[1]


def qualify(evidence, work):
    native = development_tests.load('capacity_native_ci', 'native-ci.py')
    history = development_tests.load('capacity_history_build', 'history-build.py')
    capacity = development_tests.load('capacity_workloads', 'application-capacity.py')
    target = rust_release.native_target()

    class CapacityRun(native.Run):
        def stop(self, child):
            try:
                super().stop(child)
            except BaseException:
                (self.state / 'cleanup-unverified.json').write_text(
                    json.dumps({'pid': child.pid, 'cleanup_verified': False}))
                raise

    run = CapacityRun(development_tests.native_arguments(target, evidence))
    development_tests.pin_reference(run)
    run.identity()
    identity = history.capture(run.command, run.env)
    (evidence / 'reference-timezone-build.json').write_text(json.dumps(identity, indent=2) + '\n')
    revision = run.command('capacity-revision', ['git', 'rev-parse', '--short', 'HEAD']).decode().strip()
    version = rust_release.validate_version('0.0.0-capacity+' + revision)
    reference = work / ('cron-person-go.exe' if os.name == 'nt' else 'cron-person-go')
    candidate = work / target.executable
    go_scratch = work / 'go-build'
    go_scratch.mkdir()
    run.command('capacity-reference-build', [
        'go', 'build', '-ldflags', '-X main.version=' + version,
        '-o', reference, './cmd/cron-person'], timeout=900,
        env=dict(run.env, GOTMPDIR=str(go_scratch)))
    run.command('capacity-reference-build-info', ['go', 'version', '-m', reference])
    run.command('capacity-native-build', [
        'uv', 'run', '--no-project', 'python', '-B', 'scripts/rust_release.py',
        'build-native', '--version', version, '--target-dir', run.target_dir,
        '--output', candidate], timeout=2100)
    return capacity.measure(run, reference, candidate)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--evidence', type=Path)
    args = parser.parse_args(argv)
    state = ROOT / '.state'
    scratch = ROOT / '.tmp'
    state.mkdir(exist_ok=True)
    scratch.mkdir(exist_ok=True)
    if args.evidence is None:
        evidence = Path(tempfile.mkdtemp(prefix='capacity-', dir=state))
    else:
        evidence = args.evidence.resolve()
        if not evidence.is_relative_to(state.resolve()):
            parser.error('--evidence must be a new directory under .state')
        evidence.mkdir(parents=True, exist_ok=False)
    work = Path(tempfile.mkdtemp(prefix='capacity-build-', dir=scratch))
    previous = {}

    def cancel(number, _frame):
        for item in previous:
            signal.signal(item, signal.SIG_IGN)
        raise rust_release.CommandCancelled(number)

    try:
        for number in (signal.SIGINT, signal.SIGTERM):
            previous[number] = signal.signal(number, cancel)
        result = qualify(evidence, work)
        if result.get('complete') is not True:
            raise ValueError('capacity measurements did not finish')
        print(json.dumps({'complete': True, 'evidence': str(evidence / 'capacity/result.json')}))
    except (Exception, rust_release.CommandCancelled) as error:
        report = {'complete': False, 'error': rust_release.failure_message(error),
                  'evidence': str(evidence)}
        if (evidence / 'cleanup-unverified.json').exists():
            report['scratch_retained_for_cleanup'] = str(work)
        (evidence / 'incomplete.json').write_text(json.dumps(report, indent=2) + '\n')
        print(json.dumps(report), file=sys.stderr)
        return 128 + error.number if isinstance(error, rust_release.CommandCancelled) else 1
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)
        if not (evidence / 'cleanup-unverified.json').exists():
            shutil.rmtree(work)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
