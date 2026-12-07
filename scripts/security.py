"""Audit every native crate lockfile against a freshly fetched RustSec database."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
import time

import rust_release

ROOT = Path(__file__).resolve().parents[1]
AUDIT_VERSION = '0.23.0'


def lockfiles(root):
    manifests = sorted((root / 'rust').glob('*/Cargo.toml'))
    if not manifests:
        raise ValueError('no native crate manifests were found')
    paths = [manifest.with_name('Cargo.lock') for manifest in manifests]
    if any(path.is_symlink() or not path.is_file() for path in paths):
        raise ValueError('every native crate requires its own ordinary locked dependency file')
    return paths


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class Audit:
    def __init__(self, evidence):
        self.evidence = evidence
        self.commands = []
        self.failures = []
        self.environment = dict(os.environ)

    def command(self, name, argv):
        started = time.monotonic()
        status, stdout, stderr = 0, b'', b''
        try:
            result = rust_release.run_owned(list(map(str, argv)), env=self.environment,
                                           timeout=900, capture=True)
            stdout, stderr = result.stdout, result.stderr
            return stdout
        except (Exception, rust_release.CommandCancelled) as error:
            status = getattr(error, 'returncode', None) or 1
            stdout = getattr(error, 'stdout', b'') or b''
            stderr = getattr(error, 'stderr', b'') or b''
            self.failures.append({'name': name, 'error': rust_release.failure_message(error)})
            if isinstance(error, rust_release.CommandCancelled):
                raise
            return None
        finally:
            (self.evidence / (name + '.stdout.log')).write_bytes(stdout)
            (self.evidence / (name + '.stderr.log')).write_bytes(stderr)
            self.commands.append({'name': name, 'argv': list(map(str, argv)),
                                  'status': status, 'seconds': time.monotonic() - started})

    def scan(self):
        paths = lockfiles(ROOT)
        before = {path.relative_to(ROOT).as_posix(): digest(path) for path in paths}
        version = self.command('cargo-audit-version', ['cargo', 'audit', '--version'])
        # Cargo passes the subcommand name to cargo-audit. The pinned release
        # reports that invocation as `cargo-audit-audit`, including under --version.
        if version is None or version.decode().strip() != 'cargo-audit-audit ' + AUDIT_VERSION:
            raise ValueError('install the pinned scanner: cargo install --locked cargo-audit --version '
                             + AUDIT_VERSION)
        database = ROOT / '.cache/rustsec-advisory-db'
        for index, path in enumerate(paths):
            # Later audits reuse the advisory database and read the local
            # crates.io index to check for yanked versions.
            self.command('fetch-' + path.parent.name, [
                'cargo', 'fetch', '--locked', '--manifest-path', path.with_name('Cargo.toml')])
            # The first scan refreshes the database. Every remaining scan uses
            # that same revision; stale databases and failed fetches still fail.
            argv = ['cargo', 'audit', '--db', database, '--file', path, '--json']
            if index:
                argv.append('--no-fetch')
            self.command('audit-' + path.parent.name, argv)
        revision = self.command('rustsec-database-revision', [
            'git', '-C', database, 'rev-parse', '--verify', 'HEAD'])
        after = {path.relative_to(ROOT).as_posix(): digest(path) for path in paths}
        if before != after:
            raise ValueError('a native lockfile changed during its vulnerability scan')
        return {'scanner': 'cargo-audit ' + AUDIT_VERSION, 'lockfiles': before,
                'database_revision': revision.decode().strip() if revision else None}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--evidence', type=Path)
    args = parser.parse_args(argv)
    state = ROOT / '.state'
    state.mkdir(exist_ok=True)
    if args.evidence is None:
        evidence = Path(tempfile.mkdtemp(prefix='security-', dir=state))
    else:
        evidence = args.evidence.resolve()
        if not evidence.is_relative_to(state.resolve()):
            parser.error('--evidence must be a new directory under .state')
        evidence.mkdir(parents=True, exist_ok=False)
    audit = Audit(evidence)
    report, cancelled = {}, None
    try:
        report = audit.scan()
    except (Exception, rust_release.CommandCancelled) as error:
        audit.failures.append({'name': 'scan', 'error': rust_release.failure_message(error)})
        if isinstance(error, rust_release.CommandCancelled):
            cancelled = error.number
    report.update(complete=not audit.failures, failures=audit.failures, commands=audit.commands)
    (evidence / 'result.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({'complete': report['complete'], 'evidence': str(evidence / 'result.json')}))
    return 128 + cancelled if cancelled else int(bool(audit.failures))


if __name__ == '__main__':
    raise SystemExit(main())
