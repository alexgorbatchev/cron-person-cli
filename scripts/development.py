"""Run, install and register native development builds without executing Go."""
from __future__ import annotations

import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

import rust_release

ROOT = Path(__file__).resolve().parents[1]
PROGRAMS = {
    'app': ('app', 'cron-person'),
    'verifier': ('verify-release-rs', 'verify-release'),
    'bootstrap': ('bootstrap-rs', 'dev-bootstrap'),
}


def environment(agent=False):
    result = dict(os.environ)
    result.setdefault('GOROOT', '')
    result.setdefault('CARGO_TARGET_DIR', str(ROOT / '.cache/rust-development'))
    if agent:
        result['AGENT'] = '1'
    return result


def cargo_command(unit, arguments):
    directory, binary = PROGRAMS[unit]
    result = ['cargo', 'run', '--manifest-path', str(ROOT / f'rust/{directory}/Cargo.toml'),
              '--locked', '--offline', '--bin', binary]
    if unit == 'bootstrap':
        result += ['--no-default-features']
    return [*result, '--', *arguments]


def install_directory(env):
    if env.get('GOBIN'):
        directory = Path(env['GOBIN'])
    elif env.get('GOPATH'):
        directory = Path(env['GOPATH'].split(os.pathsep)[0]) / 'bin'
    else:
        directory = Path.home() / 'go/bin'
    if not directory.is_absolute():
        raise ValueError('the installation directory must be absolute')
    return directory


def install(source, directory):
    destination = directory / source.name
    directory.mkdir(parents=True, exist_ok=True)
    descriptor, temporary = tempfile.mkstemp(prefix='.' + source.name + '-', dir=directory)
    os.close(descriptor)
    try:
        shutil.copy2(source, temporary)
        os.replace(temporary, destination)
    finally:
        Path(temporary).unlink(missing_ok=True)
    return destination


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    run = commands.add_parser('run')
    run.add_argument('--built', action='store_true')
    run.add_argument('--agent', action='store_true')
    run.add_argument('unit', choices=PROGRAMS)
    run.add_argument('arguments', nargs=argparse.REMAINDER)
    commands.add_parser('install')
    bootstrap = commands.add_parser('bootstrap')
    bootstrap.add_argument('dotfiles_directory', type=Path)
    args = parser.parse_args(argv)
    try:
        env = environment(getattr(args, 'agent', False))
        if args.command in ('install', 'bootstrap'):
            version = rust_release.selected_version(argparse.Namespace(
                version=None, tag=None, development=args.command == 'bootstrap'), ROOT)
            # The qualified bootstrap entrypoint expects this exact source path
            # on every OS, matching the original development recipe.
            output = ROOT / 'bin/cron-person' if args.command == 'bootstrap' else None
            receipt = rust_release.build_native(version, Path(env['CARGO_TARGET_DIR']), output)
            if args.command == 'install':
                print(install(Path(receipt['output']), install_directory(env)))
                return 0
            env['dotfiles_dir'] = str(args.dotfiles_directory.resolve())
            command = cargo_command('bootstrap', [])
        else:
            if args.built and args.unit != 'app':
                parser.error('--built is available for the application only')
            command = ([str(ROOT / 'bin' / rust_release.native_target().executable),
                        *args.arguments] if args.built else cargo_command(args.unit, args.arguments))
            if args.unit == 'verifier' and not env.get('GITHUB_TOKEN'):
                try:
                    token = subprocess.run(['gh', 'auth', 'token'], capture_output=True, timeout=15)
                except (OSError, subprocess.SubprocessError):
                    token = None
                if token is not None and token.returncode == 0:
                    env['GITHUB_TOKEN'] = token.stdout.decode().strip()
        os.chdir(ROOT)
        os.execvpe(command[0], command, env)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print('FAIL: ' + rust_release.failure_message(error), file=sys.stderr)
        return 1
    except rust_release.CommandCancelled as error:
        print('FAIL: ' + rust_release.failure_message(error), file=sys.stderr)
        return 128 + error.number
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
